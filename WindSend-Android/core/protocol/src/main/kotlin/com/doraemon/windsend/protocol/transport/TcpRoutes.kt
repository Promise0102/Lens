package com.doraemon.windsend.protocol.transport

import com.doraemon.windsend.protocol.device.DeviceEndpoint
import com.doraemon.windsend.protocol.transfer.ConnectionMode
import kotlinx.coroutines.withTimeoutOrNull
import java.net.InetAddress
import java.net.Socket
import com.doraemon.windsend.protocol.RustProtocol

interface SocketRoute {
    val name: String
    fun bind(socket: Socket)
    suspend fun resolve(host: String): InetAddress
}

/** Read atomically. Relay policy changes can invalidate a path without invalidating LAN reachability. */
data class RouteIdentity(
    val physical: SocketRoute?,
    val networkGeneration: Long = 0L,
    val routeRevision: Long = networkGeneration,
)

fun interface SocketRouteSelector {
    fun select(host: String, mode: ConnectionMode): RouteIdentity
    fun readiness(host: String, mode: ConnectionMode): (suspend () -> Unit)? = null

    companion object {
        private val default = RouteIdentity(null)
        val System = SocketRouteSelector { _, _ -> default }
    }
}

internal data class RouteKey(val endpoint: DeviceEndpoint, val mode: ConnectionMode, val identity: RouteIdentity)
internal enum class Path { PHYSICAL, SYSTEM }

/** A port answering the discovery scan is a hint for its own verifier only. */
class RouteHint internal constructor(internal val key: RouteKey, internal val path: Path)

internal enum class RouteSource { DISCOVERY_HINT, VERIFIED_CACHE, BYPASS_POLICY }

internal data class RoutePlan(
    val key: RouteKey,
    val first: Path,
    val verified: Boolean,
    val firstSource: RouteSource,
    val fallback: Path,
) {
    val systemFirst get() = first == Path.SYSTEM
    fun route(path: Path) = if (path == Path.SYSTEM) null else requireNotNull(key.identity.physical)

    fun fallbackDelayMs(remainingMs: Int): Long =
        RustProtocol.tcpLead(verified, key.mode == ConnectionMode.RELAY, remainingMs)
}

internal enum class RouteOutcome { VERIFIED, FAILED, INCONCLUSIVE }

class TcpRoutes(
    private val selector: SocketRouteSelector = SocketRouteSelector.System,
    private val nowNanos: () -> Long = System::nanoTime,
) {
    private data class Preference(val path: Path, val since: Long)

    private val preferences = object : LinkedHashMap<RouteKey, Preference>() {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<RouteKey, Preference>) =
            size > MAX_RECENT_ROUTES
    }

    internal suspend fun awaitReady(host: String, mode: ConnectionMode, deadline: ConnectionDeadline): Boolean {
        val remaining = deadline.remainingMillis()
        if (remaining == 0) return false
        val wait = selector.readiness(host, mode) ?: return true
        return withTimeoutOrNull(remaining.toLong()) {
            wait()
            true
        } == true
    }

    internal fun select(endpoint: DeviceEndpoint, mode: ConnectionMode) = selector.select(endpoint.host, mode)

    internal fun plan(
        endpoint: DeviceEndpoint,
        mode: ConnectionMode,
        identity: RouteIdentity = select(endpoint, mode),
        hint: RouteHint? = null,
    ): RoutePlan? {
        if (identity.physical == null) return null
        val key = RouteKey(endpoint, mode, identity)
        val hinted = hint?.takeIf { it.key == key }?.path
        val decision = synchronized(preferences) {
            val cached = preferences[key]
            RustProtocol.tcpPlan(
                hinted?.ordinal ?: -1, cached?.path?.ordinal ?: -1, cached?.let { nowNanos() - it.since } ?: 0L,
            )
        }
        return RoutePlan(
            key, Path.entries[decision[0]], decision[1] != 0,
            RouteSource.entries[decision[2]], Path.entries[decision[3]],
        )
    }

    internal fun current(plan: RoutePlan): Boolean =
        select(plan.key.endpoint, plan.key.mode) == plan.key.identity

    internal fun record(plan: RoutePlan, path: Path, outcome: RouteOutcome) {
        if (outcome == RouteOutcome.INCONCLUSIVE || !current(plan)) return
        synchronized(preferences) {
            val previous = preferences[plan.key]
            val failed = outcome == RouteOutcome.FAILED
            val now = if (failed) 0L else nowNanos()
            when (RustProtocol.tcpRecord(
                path.ordinal, failed, previous?.path?.ordinal ?: -1, now - (previous?.since ?: 0L),
            )) {
                -1 -> preferences.remove(plan.key)
                1 -> preferences[plan.key] = Preference(path, now)
                0 -> Unit
                else -> error("Invalid route observation")
            }
        }
    }

    private companion object {
        const val MAX_RECENT_ROUTES = 128
    }
}
