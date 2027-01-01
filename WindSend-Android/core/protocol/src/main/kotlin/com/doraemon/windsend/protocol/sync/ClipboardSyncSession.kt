package com.doraemon.windsend.protocol.sync

import com.doraemon.windsend.diagnostics.DiagnosticClock
import com.doraemon.windsend.diagnostics.DiagnosticErrorKind
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticOperationContext
import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.diagnostics.DiagnosticStage
import com.doraemon.windsend.diagnostics.SystemDiagnosticClock
import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.RustProtocol
import com.doraemon.windsend.protocol.transfer.ConnectionMode
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import java.util.UUID
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference
import kotlin.random.Random

enum class ClipboardSyncStatus {
    CONNECTING,
    SUBSCRIBING,
    ACTIVE,
    RECONNECTING,
    CLOSING,
    CLOSED,
}

data class ClipboardSyncSessionState(
    val sessionId: String,
    val status: ClipboardSyncStatus = ClipboardSyncStatus.CONNECTING,
    val transportMode: ConnectionMode? = null,
    val attachEpoch: Int = 0,
    val outboundAckUpTo: Long = 0L,
    val inboundAckUpTo: Long = 0L,
    val pendingOutboundCount: Int = 0,
    val pendingOutboundBytes: Int = 0,
    val reconnectAttempt: Int = 0,
    val negotiatedCapabilities: SyncCapabilities? = null,
    val closeCode: SyncCloseCode? = null,
    val lastErrorKind: DiagnosticErrorKind? = null,
    val lastErrorMessage: String? = null,
    val lastDiagnosticOpId: String? = null,
)

data class ClipboardSyncSessionConfig(
    val reconnectBackoffMs: List<Long> = DEFAULT_RECONNECT_BACKOFF_MS,
    val reconnectJitterRatio: Double = DEFAULT_RECONNECT_JITTER_RATIO,
    val subscribeAckTimeoutMs: Long = DEFAULT_SUBSCRIBE_ACK_TIMEOUT_MS,
    val heartbeatIdleMs: Long = DEFAULT_HEARTBEAT_IDLE_MS,
    val heartbeatAckTimeoutMs: Long = DEFAULT_HEARTBEAT_ACK_TIMEOUT_MS,
    val peerSilenceTimeoutMs: Long = DEFAULT_PEER_SILENCE_TIMEOUT_MS,
    val livenessTickMs: Long = DEFAULT_LIVENESS_TICK_MS,
    val closeFlushTimeoutMs: Long = DEFAULT_CLOSE_FLUSH_TIMEOUT_MS,
) {
    companion object {
        val DEFAULT_RECONNECT_BACKOFF_MS: List<Long> = listOf(0L, 1_000L, 2_000L, 4_000L, 8_000L, 15_000L)
        const val DEFAULT_RECONNECT_JITTER_RATIO: Double = 0.2
        const val DEFAULT_SUBSCRIBE_ACK_TIMEOUT_MS: Long = 10_000L
        const val DEFAULT_HEARTBEAT_IDLE_MS: Long = 30_000L
        const val DEFAULT_HEARTBEAT_ACK_TIMEOUT_MS: Long = 10_000L
        const val DEFAULT_PEER_SILENCE_TIMEOUT_MS: Long = 60_000L
        const val DEFAULT_LIVENESS_TICK_MS: Long = 1_000L
        const val DEFAULT_CLOSE_FLUSH_TIMEOUT_MS: Long = 800L
    }
}

data class InboundSyncEvent(
    val eventId: Long,
    val payload: ClipboardPayload,
    val negotiatedHtmlMode: SyncHtmlMode,
    val receivedAtEpochMs: Long,
    val diagnosticOpId: String,
)

/**
 * JVM/Rust `subscribeClipboard` v1 session coordinator managing handshake negotiation, bounded
 * outbound replay, `start`/`resume` token rotation, reconnect backoff, and correlated
 * `sessionId`/`opId` diagnostics. Delegates steady-state frame I/O to [SyncAttachLoop].
 */
class ClipboardSyncSession(
    private val deviceId: String,
    private val scope: CoroutineScope,
    private val transportConnector: ClipboardSyncTransportConnector,
    private val onInboundEvent: suspend (InboundSyncEvent) -> Unit,
    private val localCapabilities: SyncCapabilities = SyncCapabilities.defaultV1(),
    private val queueLimits: SyncQueueLimits = SyncQueueLimits(),
    private val config: ClipboardSyncSessionConfig = ClipboardSyncSessionConfig(),
    private val diagnostics: DiagnosticRecorder = DiagnosticRecorder(),
    private val clock: DiagnosticClock = SystemDiagnosticClock,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val nextRandomDouble: () -> Double = Random.Default::nextDouble,
    val sessionId: String = "sync-${UUID.randomUUID().toString().substring(0, 12)}",
) {
    private val queue = SyncOutboundQueue(sessionId = sessionId, limits = queueLimits)
    private val _state = MutableStateFlow(ClipboardSyncSessionState(sessionId = sessionId))
    val state: StateFlow<ClipboardSyncSessionState> = _state.asStateFlow()

    private val started = AtomicBoolean(false)
    private val closed = AtomicBoolean(false)
    private val activeTransportRef = AtomicReference<ClipboardSyncTransport?>(null)
    private val outboundWakeup = Channel<Unit>(Channel.CONFLATED)
    private val reconnectNowWakeup = Channel<Unit>(Channel.CONFLATED)

    private var runnerJob: Job? = null
    @Volatile private var resumeToken: String? = null
    @Volatile private var negotiatedCapabilities: SyncCapabilities? = null
    private val maxInboundEventId = AtomicLong(0L)
    private val transitionLock = Any()

    private enum class Event { DIAL, CONNECTED, ACCEPTED, RETRY, FATAL, STOP, JOINED }

    // Serialize only the status change and its JVM publication. Never hold this
    // monitor across transport I/O, a coroutine suspension or a user callback.
    private inline fun transition(
        event: Event,
        resume: Boolean = false,
        publish: (ClipboardSyncStatus, Boolean) -> Unit,
    ): Boolean = synchronized(transitionLock) {
        val decision = RustProtocol.sessionStep(_state.value.status.ordinal, event.ordinal, resume)
        if (decision < 0) return@synchronized false
        publish(ClipboardSyncStatus.entries[decision and 7], decision and 8 != 0)
        true
    }

    private val attachLoop = SyncAttachLoop(
        sessionId = sessionId,
        deviceId = deviceId,
        queue = queue,
        maxInboundEventId = maxInboundEventId,
        outboundWakeup = outboundWakeup,
        isSessionClosed = closed::get,
        onInboundEvent = onInboundEvent,
        onInboundAckUpdated = { ackId -> _state.update { it.copy(inboundAckUpTo = ackId) } },
        onQueueChanged = ::refreshQueueState,
        config = config,
        diagnostics = diagnostics,
        clock = clock,
    )

    fun start() {
        if (!started.compareAndSet(false, true)) return
        diagnostics.record(
            level = DiagnosticLevel.INFO,
            stage = DiagnosticStage.CLIPBOARD,
            event = "sync.session.start",
            sessionId = sessionId,
            deviceId = deviceId,
            fields = mapOf(
                "htmlMode" to localCapabilities.htmlMode.wireName,
                "maxBytes" to localCapabilities.maxBodyBytes.toString(),
            ),
        )
        runnerJob = scope.launch { runSessionLoop() }
    }

    fun enqueueLocalSnapshot(snapshot: ClipboardSnapshot): SyncQueueEnqueueResult {
        if (closed.get()) {
            return SyncQueueEnqueueResult.Rejected(
                kind = SyncQueueRejectionKind.PENDING_EVENT_LIMIT_EXCEEDED,
                message = "Clipboard sync session is closed",
            )
        }
        val effectiveCaps = negotiatedCapabilities ?: localCapabilities
        val result = queue.enqueue(snapshot, effectiveCaps)
        refreshQueueState()
        when (result) {
            is SyncQueueEnqueueResult.Accepted -> {
                diagnostics.record(
                    level = DiagnosticLevel.DEBUG,
                    stage = DiagnosticStage.CLIPBOARD,
                    event = "sync.outbound.enqueued",
                    sessionId = sessionId,
                    deviceId = deviceId,
                    fields = mapOf(
                        "eventId" to result.entry.eventId.toString(),
                        "kind" to result.entry.payloadKind.wireName,
                        "byteLen" to result.entry.bodyLength.toString(),
                        "source" to snapshot.source.name,
                    ),
                )
                outboundWakeup.trySend(Unit)
            }

            is SyncQueueEnqueueResult.Rejected -> {
                diagnostics.record(
                    level = DiagnosticLevel.WARN,
                    stage = DiagnosticStage.CLIPBOARD,
                    event = "sync.outbound.rejected",
                    sessionId = sessionId,
                    deviceId = deviceId,
                    fields = mapOf(
                        "rejection" to result.kind.name,
                        "reason" to result.message,
                    ),
                )
            }
        }
        return result
    }

    fun reconnectNow() {
        if (closed.get()) return
        reconnectNowWakeup.trySend(Unit)
    }

    suspend fun close(
        closeCode: SyncCloseCode = SyncCloseCode.USER_STOPPED,
        closeReason: String = "session closed locally",
    ) {
        val stopping = transition(Event.STOP) { status, _ ->
            closed.set(true)
            _state.update { it.copy(status = status, closeCode = closeCode) }
        }
        if (!stopping) {
            runnerJob?.join()
            return
        }
        val transport = activeTransportRef.getAndSet(null)
        if (transport != null) {
            withContext(NonCancellable + ioDispatcher) {
                SyncAttachLoop.bestEffortSendClose(transport, config.closeFlushTimeoutMs, closeCode, closeReason)
                runCatching { transport.close() }
            }
        }
        runnerJob?.cancel()
        runnerJob?.join()
        finalizeClosed(Event.JOINED, closeCode = closeCode, errorKind = null, errorMessage = null, opId = null)
    }

    private suspend fun runSessionLoop() {
        val schedule = LongArray(2) // attempt number and base delay
        val steps = config.reconnectBackoffMs.toLongArray()
        var woken = false
        try {
            while (!closed.get() && scope.isActive) {
                val epoch = _state.value.attachEpoch + 1
                val opId = diagnostics.nextOperationId()
                val outcome = withContext(DiagnosticOperationContext(opId)) {
                    runAttachAttempt(epoch = epoch, opId = opId)
                }
                when (outcome) {
                    is SyncAttachOutcome.FatalClose -> {
                        finalizeClosed(
                            Event.FATAL,
                            closeCode = outcome.closeCode,
                            errorKind = outcome.errorKind,
                            errorMessage = outcome.errorMessage,
                            opId = opId,
                        )
                        return
                    }

                    is SyncAttachOutcome.Retryable -> {
                        val retrying = transition(Event.RETRY) { status, _ ->
                            check(RustProtocol.retrySchedule(schedule, outcome.wasActive, woken, steps))
                            _state.update {
                                it.copy(
                                    status = status,
                                    reconnectAttempt = schedule[0].toInt(),
                                    closeCode = outcome.closeCode,
                                    lastErrorKind = outcome.errorKind,
                                    lastErrorMessage = outcome.errorMessage,
                                    lastDiagnosticOpId = opId,
                                )
                            }
                        }
                        if (!retrying) return
                        val reconnectAttempt = schedule[0].toInt()
                        val delayMs = computeBackoffMs(schedule[1])
                        diagnostics.record(
                            level = DiagnosticLevel.INFO,
                            stage = DiagnosticStage.CLIPBOARD,
                            event = "sync.reconnect.scheduled",
                            opId = opId,
                            sessionId = sessionId,
                            deviceId = deviceId,
                            errorKind = outcome.errorKind,
                            fields = mapOf(
                                "attempt" to reconnectAttempt.toString(),
                                "delayMs" to delayMs.toString(),
                                "closeCode" to (outcome.closeCode?.wireName ?: "none"),
                            ),
                        )
                        woken = awaitBackoffOrReconnectNow(delayMs)
                    }
                }
            }
        } catch (err: CancellationException) {
            if (!closed.get()) throw err
        } finally {
            activeTransportRef.getAndSet(null)?.let { leftover ->
                withContext(NonCancellable + ioDispatcher) { runCatching { leftover.close() } }
            }
        }
    }

    private suspend fun runAttachAttempt(epoch: Int, opId: String): SyncAttachOutcome {
        val dialing = transition(Event.DIAL) { status, _ ->
            _state.update {
                it.copy(
                    status = status,
                    attachEpoch = epoch,
                    transportMode = null,
                    closeCode = null,
                    lastErrorKind = null,
                    lastErrorMessage = null,
                    lastDiagnosticOpId = opId,
                )
            }
        }
        if (!dialing) return SyncAttachOutcome.FatalClose(SyncCloseCode.USER_STOPPED, null, null)
        diagnostics.record(
            level = DiagnosticLevel.INFO,
            stage = DiagnosticStage.CLIPBOARD,
            event = "sync.attach.start",
            opId = opId,
            sessionId = sessionId,
            deviceId = deviceId,
            fields = mapOf("epoch" to epoch.toString(), "isResume" to (resumeToken != null).toString()),
        )

        val transport = try {
            transportConnector.connect()
        } catch (err: CancellationException) {
            throw err
        } catch (err: Throwable) {
            val errorKind = (err as? ProtocolException)?.errorKind ?: DiagnosticErrorKind.UNKNOWN
            diagnostics.record(
                level = DiagnosticLevel.WARN,
                stage = DiagnosticStage.CLIPBOARD,
                event = "sync.attach.connect_failed",
                opId = opId,
                sessionId = sessionId,
                deviceId = deviceId,
                errorKind = errorKind,
                fields = mapOf(
                    "errorType" to err::class.java.simpleName,
                    "errorMessage" to (err.message ?: "no message"),
                ),
            )
            val fatal = RustProtocol.fatalConnect(
                errorKind.name, err is ProtocolException.RequestRejected, err is ProtocolException.UnconfirmedClipboardWrite,
            )
            return if (fatal) {
                SyncAttachOutcome.FatalClose(null, errorKind, err.message)
            } else {
                SyncAttachOutcome.Retryable(false, null, errorKind, err.message)
            }
        }

        activeTransportRef.set(transport)
        try {
            val token = resumeToken
            var request: SubscribeRequest? = null
            val subscribed = transition(Event.CONNECTED, token != null) { status, resume ->
                request = if (resume) {
                    SubscribeRequest.Resume(sessionId, checkNotNull(token), maxInboundEventId.get(), queue.replayRequirements())
                } else {
                    SubscribeRequest.Start(sessionId)
                }
                _state.update { it.copy(status = status, transportMode = transport.mode) }
            }
            if (!subscribed) return SyncAttachOutcome.FatalClose(SyncCloseCode.USER_STOPPED, null, null)
            val subscribe = SyncFrameHead.Subscribe(
                version = SyncProtocolConstants.FRAME_VERSION,
                request = checkNotNull(request),
                capabilities = localCapabilities,
            )
            transport.writeFrame(SyncFrame.headOnly(subscribe))

            val ackFrame = withTimeoutOrNull(config.subscribeAckTimeoutMs) {
                transport.readFrame(maxBodyBytes = 0)
            } ?: return SyncAttachOutcome.Retryable(
                wasActive = false,
                closeCode = null,
                errorKind = DiagnosticErrorKind.TIMEOUT,
                errorMessage = "Timed out waiting for subscribeAck",
            )

            val handshakeFailure = processSubscribeHandshakeFrame(transport, ackFrame, epoch, opId)
            if (handshakeFailure != null) return handshakeFailure

            val negotiated = negotiatedCapabilities ?: localCapabilities
            return attachLoop.run(transport = transport, negotiated = negotiated, opId = opId)
        } catch (err: CancellationException) {
            throw err
        } catch (err: ProtocolException) {
            val isFraming = err is ProtocolException.Framing
            if (isFraming) {
                SyncAttachLoop.bestEffortSendClose(
                    transport,
                    config.closeFlushTimeoutMs,
                    SyncCloseCode.PROTOCOL_ERROR,
                    err.message ?: "protocol framing error",
                )
            }
            diagnostics.record(
                level = DiagnosticLevel.WARN,
                stage = DiagnosticStage.CLIPBOARD,
                event = "sync.attach.ended",
                opId = opId,
                sessionId = sessionId,
                deviceId = deviceId,
                errorKind = err.errorKind,
                fields = mapOf("errorMessage" to (err.message ?: "no message")),
            )
            return if (isFraming) {
                SyncAttachOutcome.FatalClose(SyncCloseCode.PROTOCOL_ERROR, err.errorKind, err.message)
            } else {
                SyncAttachOutcome.Retryable(
                    wasActive = _state.value.status == ClipboardSyncStatus.ACTIVE,
                    closeCode = null,
                    errorKind = err.errorKind,
                    errorMessage = err.message,
                )
            }
        } finally {
            if (activeTransportRef.compareAndSet(transport, null)) {
                withContext(NonCancellable + ioDispatcher) { runCatching { transport.close() } }
            }
        }
    }

    private suspend fun processSubscribeHandshakeFrame(
        transport: ClipboardSyncTransport,
        frame: SyncFrame,
        epoch: Int,
        opId: String,
    ): SyncAttachOutcome? {
        return when (val head = frame.head) {
            is SyncFrameHead.SubscribeAck -> {
                val accepted = head.accepted
                val failure = when (RustProtocol.handshake(
                    head.version, SyncProtocolConstants.FRAME_VERSION, head.sessionId == sessionId,
                    head.capabilities.meetsMinimumRequirements(), accepted is SubscribeAccepted.Resume,
                    head.capabilities.coversReplayRequirements(queue.replayRequirements()),
                )) {
                    0 -> null
                    1 -> SyncCloseCode.UNSUPPORTED_VERSION to
                        "expected ${SyncProtocolConstants.FRAME_VERSION}, got ${head.version}"
                    2 -> SyncCloseCode.PROTOCOL_ERROR to "subscribeAck carried unexpected sessionId"
                    3 -> SyncCloseCode.UNSUPPORTED_CAPABILITIES to "negotiated capabilities missing textBundle"
                    else -> SyncCloseCode.UNSUPPORTED_CAPABILITIES to
                        "negotiated capabilities cannot cover queued pre-handshake events"
                }
                if (failure != null) {
                    val (code, reason) = failure
                    SyncAttachLoop.bestEffortSendClose(transport, config.closeFlushTimeoutMs, code, reason)
                    return SyncAttachOutcome.FatalClose(code, DiagnosticErrorKind.PROTOCOL_FRAMING, reason)
                }
                val activated = transition(Event.ACCEPTED, accepted is SubscribeAccepted.Resume) { status, prune ->
                    negotiatedCapabilities = head.capabilities
                    if (prune) queue.pruneAckedUpTo((accepted as SubscribeAccepted.Resume).resumeAckUpTo)
                    resumeToken = accepted.resumeToken
                    refreshQueueState()
                    _state.update {
                        it.copy(
                            status = status,
                            attachEpoch = epoch,
                            transportMode = transport.mode,
                            reconnectAttempt = 0,
                            negotiatedCapabilities = head.capabilities,
                            closeCode = null,
                            lastErrorKind = null,
                            lastErrorMessage = null,
                            lastDiagnosticOpId = opId,
                        )
                    }
                }
                if (!activated) return SyncAttachOutcome.FatalClose(SyncCloseCode.USER_STOPPED, null, null)
                diagnostics.record(
                    level = DiagnosticLevel.INFO,
                    stage = DiagnosticStage.CLIPBOARD,
                    event = "sync.attach.active",
                    opId = opId,
                    sessionId = sessionId,
                    deviceId = deviceId,
                    fields = mapOf(
                        "epoch" to epoch.toString(),
                        "transportMode" to transport.mode.wireTag,
                        "htmlMode" to head.capabilities.htmlMode.wireName,
                        "maxBytes" to head.capabilities.maxBodyBytes.toString(),
                        "pendingReplay" to queue.pendingCount().toString(),
                    ),
                )
                null
            }

            is SyncFrameHead.Close -> SyncAttachLoop.mapRemoteCloseOutcome(
                diagnostics = diagnostics,
                sessionId = sessionId,
                deviceId = deviceId,
                head = head,
                wasActive = false,
                opId = opId,
            )

            else -> {
                val reason = "Expected subscribeAck as first response frame, got ${head.wireKind}"
                SyncAttachLoop.bestEffortSendClose(transport, config.closeFlushTimeoutMs, SyncCloseCode.PROTOCOL_ERROR, reason)
                SyncAttachOutcome.FatalClose(SyncCloseCode.PROTOCOL_ERROR, DiagnosticErrorKind.PROTOCOL_FRAMING, reason)
            }
        }
    }

    private fun computeBackoffMs(base: Long): Long {
        val ratio = config.reconnectJitterRatio
        val sample = if (base > 0 && ratio > 0) nextRandomDouble() else 0.0
        return RustProtocol.backoff(base, ratio, sample)
    }

    private suspend fun awaitBackoffOrReconnectNow(delayMs: Long): Boolean {
        if (delayMs <= 0L) {
            reconnectNowWakeup.tryReceive()
            return false
        }
        return withTimeoutOrNull(delayMs) {
            reconnectNowWakeup.receive()
            true
        } ?: false
    }

    private fun refreshQueueState() {
        _state.update {
            it.copy(
                outboundAckUpTo = queue.ackUpTo(),
                pendingOutboundCount = queue.pendingCount(),
                pendingOutboundBytes = queue.pendingBytes(),
            )
        }
    }

    private fun finalizeClosed(
        event: Event,
        closeCode: SyncCloseCode?,
        errorKind: DiagnosticErrorKind?,
        errorMessage: String?,
        opId: String?,
    ) {
        val finalized = transition(event) { status, _ ->
            closed.set(true)
            _state.update {
                it.copy(
                    status = status,
                    closeCode = closeCode ?: it.closeCode,
                    lastErrorKind = errorKind,
                    lastErrorMessage = errorMessage,
                    lastDiagnosticOpId = opId ?: it.lastDiagnosticOpId,
                )
            }
        }
        if (!finalized) return
        diagnostics.record(
            level = DiagnosticLevel.INFO,
            stage = DiagnosticStage.CLIPBOARD,
            event = "sync.session.closed",
            opId = opId,
            sessionId = sessionId,
            deviceId = deviceId,
            errorKind = errorKind,
            fields = mapOf(
                "closeCode" to (closeCode?.wireName ?: "none"),
                "outboundAckUpTo" to queue.ackUpTo().toString(),
                "inboundAckUpTo" to maxInboundEventId.get().toString(),
            ),
        )
    }
}
