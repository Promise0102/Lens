package com.doraemon.windsend.protocol.transfer

import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.OperationTrace
import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.RustProtocol
import com.doraemon.windsend.protocol.client.ClientTimeouts
import com.doraemon.windsend.protocol.client.WindSendSession
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

enum class ConnectionMode(val wireTag: String) {
    DIRECT("direct"),
    RELAY("relay"),
}

enum class ConnectionPreference {
    AUTO,
    ONLY_DIRECT,
    ONLY_RELAY,
}

data class OpenedSession(
    val session: WindSendSession,
    val mode: ConnectionMode,
)

/** A relay-only preference can still be the first, indispensable connection. */
sealed interface SessionRequest {
    data class Required(val preference: ConnectionPreference) : SessionRequest
    data object ExpandRelay : SessionRequest
}

fun interface SessionConnector {
    suspend fun open(request: SessionRequest): OpenedSession
}

data class SessionPoolStats(
    val mode: ConnectionMode?,
    val peakConnections: Int,
    val totalCreated: Int,
    val reusedCount: Int,
    val activeConnections: Int,
)

/**
 * One pool per transfer. The first session selects the transport for the remaining ranges.
 * LAN workers can dial in parallel. The desktop replenishes a single idle relay bridge, so
 * [scope] owns at most one expansion and every waiting range can use a returned session.
 * Call [close] before leaving the transfer scope to cancel any unneeded dial.
 */
class SessionPool(
    private val scope: CoroutineScope,
    private val connector: SessionConnector,
    private val maxDirectConnections: Int,
    private val maxRelayConnections: Int = DEFAULT_MAX_RELAY_CONNECTIONS,
    private val relayEndTimeoutMs: Int = ClientTimeouts.DEFAULT_PROBE_TIMEOUT_MS,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val trace: OperationTrace? = null,
) {
    init {
        require(maxDirectConnections > 0) {
            "maxDirectConnections must be > 0, got $maxDirectConnections"
        }
        require(maxRelayConnections > 0) {
            "maxRelayConnections must be > 0, got $maxRelayConnections"
        }
    }

    private val mutex = Mutex()
    private val idle = ArrayDeque<AvailableSession>()
    private val waiters = ArrayDeque<CompletableDeferred<Unit>>()

    // ABI order matches pool.rs. Every transition and the corresponding object
    // queue change are serialized together, with no lock held during a dial.
    private enum class Event {
        ACQUIRE, PROBED, CONNECTED, EXPANDED, PROBE_FAILED, CONNECT_FAILED,
        EXPAND_CHECK, EXPAND_BUSY, EXPAND_AFTER_DELAY, EXPAND_FAILED, RELEASE, CANCEL_WAIT, CLOSE,
    }
    private enum class Action {
        NONE, CLOSED, EVICT, TAKE, PROBE, FOLLOW, DIRECT, RELAY, WAIT, EXPAND, ACCEPT, WAKE,
        WAKE_TWO, FAIL_ALL, RAISE, RETRY, LIMIT, RETURN, CLOSE, DRAIN, DISCARD,
    }
    private val state = LongArray(10).apply {
        this[0] = maxDirectConnections.toLong()
        this[1] = maxRelayConnections.toLong()
    }
    private var probeDeferred: CompletableDeferred<ConnectionMode?>? = null
    private var expansion: Job? = null
    private val connected = mutableSetOf<WindSendSession>()

    private fun step(event: Event, arg: Int = 0): Action {
        val healthy = when (event) {
            Event.ACQUIRE -> if (state[2] == 2L && arg == 0 && connected.any { !it.isClosed }) 1 else 0
            Event.EXPAND_CHECK, Event.EXPAND_BUSY, Event.EXPAND_AFTER_DELAY, Event.EXPAND_FAILED ->
                connected.count { !it.isClosed }
            else -> 0
        }
        return Action.entries[RustProtocol.pool(state, event.ordinal, arg, connected.size, healthy, waiters.size)]
    }

    private val OpenedSession.modeCode get() = if (mode == ConnectionMode.DIRECT) 1 else 2

    suspend fun acquire(
        preference: ConnectionPreference = ConnectionPreference.AUTO,
    ): OpenedSession {
        while (true) {
            currentCoroutineContext().ensureActive()
            val action = selectAcquireAction()
            when (action) {
                is AvailableSession -> return action.opened

                is AcquireAction.WaitProbe -> {
                    action.deferred.await()
                }

                is AcquireAction.LeadProbe -> {
                    return executeRequiredOpen(preference, action.deferred)
                }

                is AcquireAction.OpenRequired -> return executeRequiredOpen(action.preference)

                is AcquireAction.WaitCapacity -> {
                    try {
                        action.waiter.await()
                    } catch (err: CancellationException) {
                        withContext(NonCancellable) {
                            mutex.withLock {
                                val removed = waiters.remove(action.waiter)
                                if (step(Event.CANCEL_WAIT, if (removed) 1 else 0) == Action.WAKE) {
                                    wakeOneWaiterLocked()
                                }
                            }
                        }
                        throw err
                    }
                }
            }
        }
    }

    suspend fun release(opened: OpenedSession) = finish(opened, successful = true)

    suspend fun discard(opened: OpenedSession) = finish(opened, successful = false)

    internal suspend fun <T> exchange(preference: ConnectionPreference, io: suspend (OpenedSession) -> T): T {
        val opened = acquire(preference)
        var successful = false
        try {
            return io(opened).also { successful = true }
        } finally {
            finish(opened, successful)
        }
    }

    private suspend fun finish(opened: OpenedSession, successful: Boolean) {
        withContext(NonCancellable) {
            val action = mutex.withLock {
                val status = when {
                    !successful -> 2
                    opened.session.isClosed -> 1
                    else -> 0
                }
                val next = step(Event.RELEASE, status)
                if (next == Action.RETURN) {
                    idle.addLast(AvailableSession.Returned(opened))
                } else {
                    connected.remove(opened.session)
                }
                wakeOneWaiterLocked()
                next
            }
            // Never write endConnection into a failed or desynchronized relay.
            if (action != Action.RETURN) closeSessionSafely(opened, gracefulEnd = action == Action.CLOSE)
        }
    }

    suspend fun stats(): SessionPoolStats = mutex.withLock {
        SessionPoolStats(
            mode = when (state[2]) {
                1L -> ConnectionMode.DIRECT
                2L -> ConnectionMode.RELAY
                else -> null
            },
            peakConnections = state[7].toInt(),
            totalCreated = state[8].toInt(),
            reusedCount = state[9].toInt(),
            activeConnections = connected.size - idle.size,
        )
    }

    suspend fun close() {
        val toClose: List<OpenedSession>
        val pending: Job?
        withContext(NonCancellable) {
            mutex.withLock {
                pending = expansion
                if (step(Event.CLOSE) != Action.DRAIN) {
                    toClose = emptyList()
                } else {
                    toClose = idle.map { it.opened }
                    idle.clear()
                    toClose.forEach { connected.remove(it.session) }
                    while (waiters.isNotEmpty()) {
                        waiters.removeFirst().cancel(CancellationException("SessionPool closed"))
                    }
                }
            }
            pending?.cancelAndJoin()
            if (toClose.size <= 1) {
                for (opened in toClose) {
                    closeSessionSafely(opened, gracefulEnd = true)
                }
            } else {
                coroutineScope {
                    for (opened in toClose) {
                        launch { closeSessionSafely(opened, gracefulEnd = true) }
                    }
                }
            }
        }
    }

    private suspend fun selectAcquireAction(): AcquireAction = mutex.withLock {
        while (true) {
            val candidate = idle.lastOrNull()
            val availability = when {
                candidate == null -> 0
                candidate.opened.session.isClosed -> 3
                candidate is AvailableSession.Returned -> 2
                else -> 1
            }
            when (val action = step(Event.ACQUIRE, availability)) {
                Action.CLOSED -> throw CancellationException("SessionPool is closed")
                Action.EVICT -> connected.remove(idle.removeLast().opened.session)
                Action.TAKE -> return@withLock idle.removeLast()
                Action.FOLLOW -> return@withLock AcquireAction.WaitProbe(checkNotNull(probeDeferred))
                Action.PROBE -> {
                    val probe = CompletableDeferred<ConnectionMode?>()
                    probeDeferred = probe
                    return@withLock AcquireAction.LeadProbe(probe)
                }
                Action.DIRECT -> return@withLock AcquireAction.OpenRequired(ConnectionPreference.ONLY_DIRECT)
                Action.RELAY -> return@withLock AcquireAction.OpenRequired(ConnectionPreference.ONLY_RELAY)
                Action.WAIT -> return@withLock waitForCapacityLocked()
                Action.EXPAND -> {
                    val waiter = waitForCapacityLocked()
                    expansion = scope.launch { expandRelay() }
                    return@withLock waiter
                }
                else -> error("Invalid pool action $action")
            }
        }
        @Suppress("UNREACHABLE_CODE")
        error("Unreachable")
    }

    private fun waitForCapacityLocked(): AcquireAction.WaitCapacity {
        val waiter = CompletableDeferred<Unit>()
        waiters.addLast(waiter)
        return AcquireAction.WaitCapacity(waiter)
    }

    private suspend fun executeRequiredOpen(
        preference: ConnectionPreference,
        probe: CompletableDeferred<ConnectionMode?>? = null,
    ): OpenedSession {
        val opened = try {
            connector.open(SessionRequest.Required(preference))
        } catch (err: Throwable) {
            withContext(NonCancellable) {
                mutex.withLock {
                    val event = if (probe != null) Event.PROBE_FAILED else Event.CONNECT_FAILED
                    val action = step(event, if (err is CancellationException) 1 else 0)
                    if (probe != null) {
                        probeDeferred = null
                        if (action == Action.WAKE) probe.complete(null) else probe.completeExceptionally(err)
                        wakeOneWaiterLocked()
                    } else if (action == Action.FAIL_ALL) {
                        failWaitersLocked(err)
                    } else {
                        wakeOneWaiterLocked()
                    }
                }
            }
            throw err
        }
        val accepted = withContext(NonCancellable) {
            mutex.withLock {
                val event = if (probe != null) Event.PROBED else Event.CONNECTED
                val action = step(event, opened.modeCode)
                if (probe != null) probeDeferred = null
                if (action == Action.CLOSE) {
                    probe?.cancel(CancellationException("SessionPool closed during probe"))
                    wakeOneWaiterLocked()
                    false
                } else {
                    connected.add(opened.session)
                    probe?.complete(opened.mode)
                    if (action == Action.WAKE) wakeOneWaiterLocked()
                    true
                }
            }
        }
        if (!accepted) {
            closeSessionSafely(opened, gracefulEnd = true)
            val phase = if (probe != null) "probe" else "required connect"
            throw CancellationException("SessionPool closed during $phase")
        }
        return opened
    }

    private suspend fun expandRelay() {
        val opened = try {
            if (!expansionNeeded()) return
            try {
                connector.open(SessionRequest.ExpandRelay)
            } catch (busy: ProtocolException.RelayDeviceBusy) {
                // The desktop replenishes its single idle bridge after each handoff. Give it one
                // opportunity to catch up, without taking a range away from a returning session.
                if (mutex.withLock { step(Event.EXPAND_BUSY) != Action.RETRY }) throw busy
                delay(BRIDGE_REPLENISH_DELAY_MS)
                if (!expansionNeeded(busy)) return
                trace?.milestone(
                    event = "transfer.relay.expansion_retry",
                    level = DiagnosticLevel.DEBUG,
                    fields = mapOf("delayMs" to BRIDGE_REPLENISH_DELAY_MS.toString()),
                )
                connector.open(SessionRequest.ExpandRelay)
            }
        } catch (err: Throwable) {
            finishFailedExpansion(err)
            return
        }

        withContext(NonCancellable) {
            val accepted = mutex.withLock {
                expansion = null
                val action = step(Event.EXPANDED, opened.modeCode)
                if (action == Action.CLOSE) return@withLock false
                connected.add(opened.session)
                idle.addLast(AvailableSession.Fresh(opened))
                wakeOneWaiterLocked()
                if (action == Action.WAKE_TWO) wakeOneWaiterLocked()
                true
            }
            if (!accepted) closeSessionSafely(opened, gracefulEnd = false)
        }
    }

    private suspend fun expansionNeeded(busy: ProtocolException.RelayDeviceBusy? = null): Boolean =
        mutex.withLock {
            val event = if (busy == null) Event.EXPAND_CHECK else Event.EXPAND_AFTER_DELAY
            when (step(event)) {
                Action.RAISE -> throw checkNotNull(busy)
                Action.EXPAND -> true
                else -> {
                    expansion = null
                    wakeOneWaiterLocked()
                    false
                }
            }
        }

    private suspend fun finishFailedExpansion(err: Throwable) = withContext(NonCancellable) {
        val limit = mutex.withLock {
            expansion = null
            val soft = err is ProtocolException.RelayDeviceBusy || err is ProtocolException.Timeout
            when (step(Event.EXPAND_FAILED, if (soft) 1 else 0)) {
                Action.LIMIT -> {
                    wakeOneWaiterLocked()
                    state[1].toInt()
                }
                Action.FAIL_ALL -> {
                    failWaitersLocked(err)
                    null
                }
                Action.RAISE -> throw err
                else -> null
            }
        }
        if (limit != null && err is ProtocolException) {
            trace?.milestone(
                event = "transfer.relay.reuse_existing",
                level = DiagnosticLevel.INFO,
                fields = mapOf("reason" to err.errorKind.name, "limit" to limit.toString()),
            )
        }
    }

    private fun failWaitersLocked(err: Throwable) {
        while (waiters.isNotEmpty()) waiters.removeFirst().completeExceptionally(err)
    }

    private fun wakeOneWaiterLocked() {
        while (waiters.isNotEmpty()) {
            val next = waiters.removeFirst()
            if (next.complete(Unit)) {
                return
            }
        }
    }

    private suspend fun closeSessionSafely(opened: OpenedSession, gracefulEnd: Boolean) {
        if (gracefulEnd && opened.mode == ConnectionMode.RELAY && !opened.session.isClosed) {
            runCatching {
                opened.session.endConnection(writeTimeoutMs = relayEndTimeoutMs)
            }
        }
        withContext(NonCancellable + ioDispatcher) {
            runCatching { opened.session.close() }
        }
    }

    private sealed interface AvailableSession : AcquireAction {
        val opened: OpenedSession
        class Fresh(override val opened: OpenedSession) : AvailableSession
        class Returned(override val opened: OpenedSession) : AvailableSession
    }

    private sealed interface AcquireAction {
        data class WaitProbe(val deferred: CompletableDeferred<ConnectionMode?>) : AcquireAction
        data class LeadProbe(val deferred: CompletableDeferred<ConnectionMode?>) : AcquireAction
        data class OpenRequired(val preference: ConnectionPreference) : AcquireAction
        data class WaitCapacity(val waiter: CompletableDeferred<Unit>) : AcquireAction
    }

    companion object {
        const val DEFAULT_MAX_RELAY_CONNECTIONS: Int = 2
        private const val BRIDGE_REPLENISH_DELAY_MS = 500L
    }
}
