package com.doraemon.windsend.protocol.transport

import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.protocol.RustProtocol
import com.doraemon.windsend.protocol.device.DeviceEndpoint
import com.doraemon.windsend.protocol.transfer.ConnectionMode
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.selects.select
import kotlinx.coroutines.withTimeoutOrNull
import java.io.IOException
import java.net.InetSocketAddress
import java.net.Socket
import java.net.SocketTimeoutException
import java.util.concurrent.atomic.AtomicReference

/** Only TCP dials can overlap. The connector gets exactly one socket before starting its handshake. */
class TcpDialer(
    private val routes: TcpRoutes = TcpRoutes(),
    private val diagnostics: DiagnosticRecorder? = null,
    private val systemDns: HostResolver = BlockingDns(),
    private val dialDispatcher: CoroutineDispatcher = Dispatchers.IO,
) {
    internal data class DialTarget(
        val endpoint: DeviceEndpoint,
        val mode: ConnectionMode,
        val deadline: ConnectionDeadline,
        val identity: RouteIdentity,
    )

    // Readiness can change the network. Capture it before I/O so even a failed dial has an owner.
    internal suspend fun selectTarget(
        endpoint: DeviceEndpoint,
        mode: ConnectionMode,
        deadline: ConnectionDeadline,
    ): DialTarget {
        currentCoroutineContext().ensureActive()
        if (!routes.awaitReady(endpoint.host, mode, deadline)) {
            throw SocketTimeoutException("Route readiness deadline exceeded")
        }
        deadline.requireMillis(TCP_TIMEOUT_MESSAGE)
        return DialTarget(endpoint, mode, deadline, routes.select(endpoint, mode))
    }

    internal suspend fun connect(
        target: DialTarget,
        hint: RouteHint? = null,
        trackSocket: (Socket) -> Unit,
    ): NetworkResult.Success<Socket> {
        val (endpoint, mode, deadline, identity) = target
        val plan = routes.plan(endpoint, mode, identity, hint)
        if (plan == null) {
            val socket = dial(endpoint, null, identity.networkGeneration, deadline, trackSocket)
            return NetworkResult.Success(socket, identity.networkGeneration)
        }
        val fallbackDelayMs = plan.fallbackDelayMs(deadline.requireMillis(TCP_TIMEOUT_MESSAGE))
        val trace = if (diagnostics != null && currentCoroutineContext()[AggregateRouteDiagnostics] == null) {
            TcpRouteTrace(diagnostics, plan, fallbackDelayMs)
        } else null
        val winner = try {
            race(plan, deadline, fallbackDelayMs, trackSocket, trace)
        } catch (err: Exception) {
            trace?.failed(err)
            throw err
        }
        // A fallback on a newly selected system network says nothing about the original path.
        val verification = if (winner.identity == identity) RouteVerification(routes, plan, winner.path) else null
        trace?.connected(winner.path, winner.identity)
        return NetworkResult.Success(winner.socket, winner.identity.networkGeneration, verification)
    }

    private data class Connected(val path: Path, val socket: Socket, val identity: RouteIdentity)

    private suspend fun dialCandidate(
        plan: RoutePlan,
        path: Path,
        deadline: ConnectionDeadline,
        publish: (Socket) -> Unit,
    ): Result<Connected> {
        val (endpoint, mode, identity) = plan.key
        return try {
            val selected = routes.select(endpoint, mode)
            val physicalPlan = plan.takeIf { path == Path.PHYSICAL }
            if (physicalPlan != null && selected != identity) return Result.failure(IOException(ROUTE_UNAVAILABLE))
            val socket = dial(endpoint, physicalPlan, selected.networkGeneration, deadline, publish)
            Result.success(Connected(path, socket, selected))
        } catch (err: Exception) {
            // Closing a losing socket can surface as an I/O failure. Only independent
            // connection failures count against a previously verified preference.
            currentCoroutineContext().ensureActive()
            if (err !is IOException && err !is SecurityException) throw err
            if (plan.verified && path == plan.first) routes.record(plan, path, RouteOutcome.FAILED)
            Result.failure(err)
        }
    }

    private enum class Dial { RACE, FIRST, SECOND, REVALIDATE }

    private suspend fun race(
        plan: RoutePlan,
        deadline: ConnectionDeadline,
        fallbackDelayMs: Long,
        trackSocket: (Socket) -> Unit,
        trace: TcpRouteTrace?,
    ): Connected {
        val firstSocket = AtomicReference<Socket>()
        val nextSocket = AtomicReference<Socket>()
        fun choose(slot: Dial, success: Boolean, remaining: Int = 0) =
            Dial.entries[RustProtocol.tcpRace(slot.ordinal, success, remaining, plan.systemFirst)]
        fun release(winner: Dial?) {
            val mask = RustProtocol.tcpRelease(winner?.ordinal ?: 0)
            if (mask and 1 != 0) firstSocket.getAndSet(null)?.let { runCatching { it.close() } }
            if (mask and 2 != 0) nextSocket.getAndSet(null)?.let { runCatching { it.close() } }
        }
        try {
            val connected = coroutineScope {
                fun start(path: Path, slot: AtomicReference<Socket>) = async(dialDispatcher) {
                    dialCandidate(plan, path, deadline, slot::set)
                }
                var winner: Dial? = null
                val first = start(plan.first, firstSocket)
                try {
                    // The timer expires only the head start. A completed dial has priority.
                    val early = withTimeoutOrNull(fallbackDelayMs) { first.await() }
                        ?: if (first.isCompleted) first.await() else null
                    val ready = early?.isSuccess == true
                    var decision = choose(Dial.RACE, ready, if (ready) 0 else deadline.remainingMillis())
                    if (decision == Dial.REVALIDATE) decision = choose(Dial.REVALIDATE, routes.current(plan))
                    if (decision == Dial.FIRST) {
                        first.await().getOrThrow().also { winner = decision }
                    } else {
                        trace?.fallbackStarted(early?.exceptionOrNull(), deadline.remainingMillis())
                        val second = start(plan.fallback, nextSocket)
                        try {
                            val selected = select<Dial> {
                                first.onAwait { choose(Dial.FIRST, it.isSuccess) }
                                second.onAwait { choose(Dial.SECOND, it.isSuccess) }
                            }
                            val chosen = if (selected == Dial.FIRST) first else second
                            chosen.await().getOrThrow().also { winner = selected }
                        } finally {
                            second.cancel()
                        }
                    }
                } finally {
                    // Release before joining a blocked loser. A late socket checks cancellation
                    // immediately after publication and remains owned by its dial until then.
                    first.cancel()
                    release(winner)
                }
            }
            trackSocket(connected.socket)
            currentCoroutineContext().ensureActive()
            return connected
        } catch (err: Throwable) {
            release(null)
            throw err
        }
    }

    private suspend fun dial(
        endpoint: DeviceEndpoint,
        physicalPlan: RoutePlan?,
        generation: Long,
        deadline: ConnectionDeadline,
        trackSocket: (Socket) -> Unit,
    ): Socket {
        deadline.requireMillis(TCP_TIMEOUT_MESSAGE)
        val socket = Socket()
        try {
            // Publish before checking cancellation so a late dial cannot escape its owner.
            trackSocket(socket)
            currentCoroutineContext().ensureActive()
            socket.tcpNoDelay = true
            val route = physicalPlan?.route(Path.PHYSICAL)
            route?.bind(socket)
            val host = endpoint.host
            // Numeric LAN addresses never need a resolver thread or a timeout coroutine.
            val address = numericAddress(host) ?: withTimeoutOrNull(deadline.requireMillis("DNS lookup deadline exceeded").toLong()) {
                // Binding can block across a policy change. A revoked network must not see a new DNS request.
                if (physicalPlan != null && !routes.current(physicalPlan)) throw IOException(ROUTE_UNAVAILABLE)
                route?.resolve(host) ?: systemDns.resolve(host, generation)
            } ?: throw SocketTimeoutException("DNS lookup deadline exceeded")
            currentCoroutineContext().ensureActive()
            // VPN policy may have changed while the network-specific resolver was suspended.
            if (physicalPlan != null && !routes.current(physicalPlan)) throw IOException(ROUTE_UNAVAILABLE)
            socket.connect(InetSocketAddress(address, endpoint.port), deadline.requireMillis(TCP_TIMEOUT_MESSAGE))
            currentCoroutineContext().ensureActive()
            return socket
        } catch (err: Throwable) {
            runCatching { socket.close() }
            throw err
        }
    }

    private companion object {
        const val TCP_TIMEOUT_MESSAGE = "TCP connect deadline exceeded"
        const val ROUTE_UNAVAILABLE = "Route no longer available"
    }
}
