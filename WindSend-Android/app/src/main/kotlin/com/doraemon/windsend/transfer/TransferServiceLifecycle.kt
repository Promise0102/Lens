package com.doraemon.windsend.transfer

import com.doraemon.windsend.runtime.RustRuntime
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

/**
 * Confined to the service main dispatcher. The last notify must return before the only
 * stop request, even if the registry drains while Android is building or posting progress.
 */
internal class TransferServiceLifecycle(
    private val scope: CoroutineScope,
    private val registry: ActiveTransferRegistry,
    private val elapsedMs: () -> Long,
    private val promote: (ForegroundSessionId, Collection<ActiveTransferState>) -> Boolean,
    private val publish: (ForegroundSessionId, Collection<ActiveTransferState>) -> Unit,
    private val stop: (ForegroundSessionId, Int) -> Unit,
) {
    private data class Observation(val sessionId: ForegroundSessionId, val job: Job)

    // Owned by the main dispatcher: active, latest start ID, last publish time.
    private val state = LongArray(3)

    private var observation: Observation? = null

    fun start(sessionId: ForegroundSessionId, startId: Int) {
        // A grant refresh also advances Android's startId. Only the latest observer may stop.
        observation?.job?.cancel()
        observation = null
        val initial = registry.transfersFor(sessionId)
        // Android still expects promotion if the transfer finished before onStartCommand.
        val promoted = promote(sessionId, initial)
        if (RustRuntime.service(state, START, startId, elapsedMs(), promoted, initial.size) == STOP) {
            stop(sessionId, startId)
            return
        }

        var lastPublished = initial
        val observer = scope.launch(start = CoroutineStart.LAZY) {
            registry.serviceChanges
                .map { registry.transfersFor(sessionId) }
                .first { current ->
                    val changed = notificationContextChanged(lastPublished, current)
                    when (RustRuntime.service(state, UPDATE, startId, elapsedMs(), changed, current.size)) {
                        STOP -> return@first true
                        PUBLISH -> {
                            publish(sessionId, current)
                            lastPublished = current
                        }
                    }
                    false
                }
            observation = null
            stop(sessionId, startId)
        }
        observation = Observation(sessionId, observer)
        observer.start()
    }

    fun timeout(startId: Int): ForegroundSessionId? {
        val current = observation ?: return null
        if (RustRuntime.service(state, TIMEOUT, startId, 0L, false, 0) != CANCEL) return null
        observation = null
        current.job.cancel()
        registry.cancelSessionOnTimeout(current.sessionId)
        stop(current.sessionId, startId)
        return current.sessionId
    }

    // StateFlow can skip the overlap between two transfers. A stalled successor may never
    // emit another progress update, so compare against the last post in display order.
    private fun notificationContextChanged(
        previous: Collection<ActiveTransferState>,
        current: Collection<ActiveTransferState>,
    ): Boolean {
        if (previous.size != current.size) return true
        val published = previous.iterator()
        return current.any { transfer ->
            val prior = published.next()
            prior.transferId != transfer.transferId ||
                prior.deviceId != transfer.deviceId ||
                prior.deviceName != transfer.deviceName ||
                prior.direction != transfer.direction ||
                prior.phase != transfer.phase
        }
    }

    private companion object {
        const val START = 0
        const val UPDATE = 1
        const val TIMEOUT = 2
        const val STOP = 2
        const val PUBLISH = 3
        const val CANCEL = 4
    }
}
