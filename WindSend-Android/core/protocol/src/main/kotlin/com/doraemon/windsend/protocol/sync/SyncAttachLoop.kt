package com.doraemon.windsend.protocol.sync

import com.doraemon.windsend.diagnostics.DiagnosticClock
import com.doraemon.windsend.diagnostics.DiagnosticErrorKind
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.diagnostics.DiagnosticStage
import com.doraemon.windsend.diagnostics.putFailureDetails
import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.RustProtocol
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicReference

internal sealed interface SyncAttachOutcome {
    data class FatalClose(
        val closeCode: SyncCloseCode?,
        val errorKind: DiagnosticErrorKind?,
        val errorMessage: String?,
    ) : SyncAttachOutcome

    data class Retryable(
        val wasActive: Boolean,
        val closeCode: SyncCloseCode?,
        val errorKind: DiagnosticErrorKind?,
        val errorMessage: String?,
    ) : SyncAttachOutcome
}

/**
 * Runs the full-duplex steady-state loop for one active `subscribeClipboard` attach generation:
 * ordered inbound frame dispatch, prioritized outbound writer pump (ACK > HeartbeatAck > Event >
 * Heartbeat), and chunk-level peer silence + heartbeat ACK liveness watchdogs.
 */
internal class SyncAttachLoop(
    private val sessionId: String,
    private val deviceId: String,
    private val queue: SyncOutboundQueue,
    private val maxInboundEventId: AtomicLong,
    private val outboundWakeup: Channel<Unit>,
    private val isSessionClosed: () -> Boolean,
    private val onInboundEvent: suspend (InboundSyncEvent) -> Unit,
    private val onInboundAckUpdated: (Long) -> Unit,
    private val onQueueChanged: () -> Unit,
    private val config: ClipboardSyncSessionConfig,
    private val diagnostics: DiagnosticRecorder,
    private val clock: DiagnosticClock,
) {
    suspend fun run(
        transport: ClipboardSyncTransport,
        negotiated: SyncCapabilities,
        opId: String,
    ): SyncAttachOutcome {
        val attach = Attach(clock.monotonicNanos(), maxInboundEventId.get(), queue.ackUpTo())
        val outcomeRef = AtomicReference<SyncAttachOutcome?>(null)

        fun finishAttach(outcome: SyncAttachOutcome) {
            if (outcomeRef.compareAndSet(null, outcome)) {
                runCatching { transport.close() }
            }
        }

        // Trigger immediate replay of any queued entries accumulated prior to or during reconnect.
        outboundWakeup.trySend(Unit)

        coroutineScope {
            val writerJob = launch {
                runWriterLoop(
                    transport = transport,
                    opId = opId,
                    attach = attach,
                    hasOutcome = { outcomeRef.get() != null },
                    finishAttach = ::finishAttach,
                )
            }

            val livenessJob = launch {
                runLivenessWatchdog(
                    opId = opId,
                    attach = attach,
                    hasOutcome = { outcomeRef.get() != null },
                    finishAttach = ::finishAttach,
                )
            }

            try {
                runReaderLoop(
                    transport = transport,
                    negotiated = negotiated,
                    opId = opId,
                    attach = attach,
                    hasOutcome = { outcomeRef.get() != null },
                    finishAttach = ::finishAttach,
                )
            } finally {
                writerJob.cancel()
                livenessJob.cancel()
            }
        }

        return outcomeRef.get() ?: SyncAttachOutcome.Retryable(
            wasActive = true,
            closeCode = null,
            errorKind = DiagnosticErrorKind.NETWORK_UNREACHABLE,
            errorMessage = "Transport ended",
        )
    }

    private suspend fun runWriterLoop(
        transport: ClipboardSyncTransport,
        opId: String,
        attach: Attach,
        hasOutcome: () -> Boolean,
        finishAttach: (SyncAttachOutcome) -> Unit,
    ) {
        try {
            while (!hasOutcome() && !isSessionClosed()) {
                val targetAck = maxInboundEventId.get()
                val entry = queue.nextAfter(attach.lastSent())
                when (attach.step(Attach.POLL, a = targetAck, b = entry?.eventId ?: 0L)) {
                    0L -> outboundWakeup.receive()
                    1L -> {
                        transport.writeFrame(SyncFrame.headOnly(SyncFrameHead.Ack(targetAck)))
                        attach.step(Attach.ACTIVITY, clock.monotonicNanos())
                    }
                    2L -> transport.writeFrame(SyncFrame.headOnly(SyncFrameHead.HeartbeatAck))
                    3L -> {
                        val nextOutbound = checkNotNull(entry)
                        transport.writeFrame(nextOutbound.toEventFrame())
                        attach.step(Attach.ACTIVITY, clock.monotonicNanos())
                        diagnostics.record(
                            level = DiagnosticLevel.DEBUG,
                            stage = DiagnosticStage.CLIPBOARD,
                            event = "sync.event.sent",
                            opId = opId,
                            sessionId = sessionId,
                            deviceId = deviceId,
                            fields = mapOf(
                                "eventId" to nextOutbound.eventId.toString(),
                                "kind" to nextOutbound.payloadKind.wireName,
                                "byteLen" to nextOutbound.bodyLength.toString(),
                            ),
                        )
                    }
                    4L -> {
                        transport.writeFrame(SyncFrame.headOnly(SyncFrameHead.Heartbeat))
                        attach.step(Attach.SENT_PING, clock.monotonicNanos())
                    }
                    else -> error("Invalid outbound action")
                }
            }
        } catch (err: CancellationException) {
            throw err
        } catch (err: Throwable) {
            val kind = (err as? ProtocolException)?.errorKind ?: DiagnosticErrorKind.NETWORK_UNREACHABLE
            finishAttach(
                SyncAttachOutcome.Retryable(
                    wasActive = true,
                    closeCode = null,
                    errorKind = kind,
                    errorMessage = err.message,
                ),
            )
        }
    }

    private suspend fun runLivenessWatchdog(
        opId: String,
        attach: Attach,
        hasOutcome: () -> Boolean,
        finishAttach: (SyncAttachOutcome) -> Unit,
    ) {
        val silenceNanos = TimeUnit.MILLISECONDS.toNanos(config.peerSilenceTimeoutMs)
        val idleNanos = TimeUnit.MILLISECONDS.toNanos(config.heartbeatIdleMs)
        val probeTimeoutNanos = TimeUnit.MILLISECONDS.toNanos(config.heartbeatAckTimeoutMs)
        while (!hasOutcome() && !isSessionClosed()) {
            delay(config.livenessTickMs)
            val action = attach.step(Attach.TICK, clock.monotonicNanos(), silenceNanos, probeTimeoutNanos, idleNanos)
            when (action) {
                0L -> continue
                1L -> {
                    outboundWakeup.trySend(Unit)
                    continue
                }
            }
            val silence = action == -1L
            diagnostics.record(
                level = DiagnosticLevel.WARN,
                stage = DiagnosticStage.CLIPBOARD,
                event = if (silence) "sync.liveness.peer_silence_timeout" else "sync.liveness.heartbeat_ack_timeout",
                opId = opId, sessionId = sessionId, deviceId = deviceId,
            )
            finishAttach(
                SyncAttachOutcome.Retryable(
                    wasActive = true, closeCode = null, errorKind = DiagnosticErrorKind.TIMEOUT,
                    errorMessage = if (silence) "Peer silence timeout exceeded" else "Heartbeat ACK timeout exceeded",
                ),
            )
            return
        }
    }

    private suspend fun runReaderLoop(
        transport: ClipboardSyncTransport,
        negotiated: SyncCapabilities,
        opId: String,
        attach: Attach,
        hasOutcome: () -> Boolean,
        finishAttach: (SyncAttachOutcome) -> Unit,
    ) {
        while (!hasOutcome() && !isSessionClosed()) {
            val frame = transport.readFrame(
                maxBodyBytes = negotiated.maxBodyBytes,
                onReadProgress = { attach.step(Attach.PROGRESS, clock.monotonicNanos()) },
            )
            if (frame == null) {
                finishAttach(
                    SyncAttachOutcome.Retryable(
                        wasActive = true,
                        closeCode = null,
                        errorKind = DiagnosticErrorKind.NETWORK_UNREACHABLE,
                        errorMessage = "Peer closed transport",
                    ),
                )
                return
            }
            attach.step(Attach.PROGRESS, clock.monotonicNanos())
            when (val head = frame.head) {
                is SyncFrameHead.Event -> {
                    val protocolFailure = handleInboundEventFrame(
                        transport = transport,
                        head = head,
                        body = frame.body,
                        negotiated = negotiated,
                        attach = attach,
                    )
                    if (protocolFailure != null) {
                        finishAttach(protocolFailure)
                        return
                    }
                }

                is SyncFrameHead.Ack -> {
                    attach.step(Attach.ACTIVITY, clock.monotonicNanos())
                    queue.pruneAckedUpTo(head.ackUpTo)
                    onQueueChanged()
                    diagnostics.record(
                        level = DiagnosticLevel.DEBUG,
                        stage = DiagnosticStage.CLIPBOARD,
                        event = "sync.ack.received",
                        opId = opId,
                        sessionId = sessionId,
                        deviceId = deviceId,
                        fields = mapOf("ackUpTo" to head.ackUpTo.toString()),
                    )
                }

                SyncFrameHead.Heartbeat -> {
                    attach.step(Attach.PING)
                    outboundWakeup.trySend(Unit)
                }

                SyncFrameHead.HeartbeatAck -> {
                    attach.step(Attach.PONG, clock.monotonicNanos())
                }

                is SyncFrameHead.Close -> {
                    attach.step(Attach.ACTIVITY, clock.monotonicNanos())
                    finishAttach(mapRemoteCloseOutcome(diagnostics, sessionId, deviceId, head, wasActive = true, opId = opId))
                    return
                }

                is SyncFrameHead.Subscribe, is SyncFrameHead.SubscribeAck -> {
                    val reason = "Unexpected steady-state frame ${head.wireKind}"
                    bestEffortSendClose(transport, config.closeFlushTimeoutMs, SyncCloseCode.PROTOCOL_ERROR, reason)
                    finishAttach(
                        SyncAttachOutcome.FatalClose(
                            SyncCloseCode.PROTOCOL_ERROR,
                            DiagnosticErrorKind.PROTOCOL_FRAMING,
                            reason,
                        ),
                    )
                    return
                }
            }
        }
    }

    private suspend fun handleInboundEventFrame(
        transport: ClipboardSyncTransport,
        head: SyncFrameHead.Event,
        body: ByteArray,
        negotiated: SyncCapabilities,
        attach: Attach,
    ): SyncAttachOutcome.FatalClose? {
        val currentMax = maxInboundEventId.get()
        val status = when {
            !negotiated.supportsPayloadKind(head.payloadKind) -> -1L
            body.size > negotiated.maxBodyBytes -> -2L
            else -> 0L
        }
        val reason = when (attach.step(Attach.EVENT, clock.monotonicNanos(), head.eventId, currentMax, status)) {
            0L -> null
            1L -> {
                outboundWakeup.trySend(Unit)
                return null
            }
            -1L -> "Inbound event kind ${head.payloadKind.wireName} outside negotiated capabilities"
            -2L -> "Inbound event body ${body.size} exceeds maxBodyBytes ${negotiated.maxBodyBytes}"
            else -> "Expected inbound eventId ${currentMax + 1L}, got ${head.eventId}"
        }
        if (reason != null) {
            bestEffortSendClose(transport, config.closeFlushTimeoutMs, SyncCloseCode.PROTOCOL_ERROR, reason)
            return SyncAttachOutcome.FatalClose(SyncCloseCode.PROTOCOL_ERROR, DiagnosticErrorKind.PROTOCOL_FRAMING, reason)
        }

        val payload = ClipboardPayloadCodec.decodeBody(head.payloadKind, body)
        val eventOpId = diagnostics.nextOperationId()
        diagnostics.record(
            level = DiagnosticLevel.DEBUG,
            stage = DiagnosticStage.CLIPBOARD,
            event = "sync.event.received",
            opId = eventOpId,
            sessionId = sessionId,
            deviceId = deviceId,
            fields = mapOf(
                "eventId" to head.eventId.toString(),
                "kind" to head.payloadKind.wireName,
                "byteLen" to body.size.toString(),
            ),
        )
        maxInboundEventId.set(head.eventId)
        onInboundAckUpdated(head.eventId)
        try {
            onInboundEvent(
                InboundSyncEvent(
                    eventId = head.eventId,
                    payload = payload,
                    negotiatedHtmlMode = negotiated.htmlMode,
                    receivedAtEpochMs = clock.epochMillis(),
                    diagnosticOpId = eventOpId,
                ),
            )
        } catch (err: CancellationException) {
            throw err
        } catch (err: Throwable) {
            diagnostics.record(
                level = DiagnosticLevel.WARN,
                stage = DiagnosticStage.CLIPBOARD,
                event = "sync.event.apply_failed",
                opId = eventOpId,
                sessionId = sessionId,
                deviceId = deviceId,
                fields = buildMap {
                    put("eventId", head.eventId.toString())
                    putFailureDetails(err)
                },
            )
        }
        outboundWakeup.trySend(Unit)
        return null
    }

    // One monitor per attach. No transport reads, writes or suspending calls under this lock.
    private class Attach(now: Long, inbound: Long, outbound: Long) {
        private val state = LongArray(8)
        init { step(0, now, inbound, outbound) }

        @Synchronized
        fun step(event: Int, now: Long = 0, a: Long = 0, b: Long = 0, c: Long = 0): Long =
            RustProtocol.attach(state, event, now, a, b, c)

        @Synchronized
        fun lastSent(): Long = state[7]

        companion object {
            const val POLL = 1
            const val TICK = 2
            const val PROGRESS = 3
            const val ACTIVITY = 4
            const val PING = 5
            const val PONG = 6
            const val SENT_PING = 7
            const val EVENT = 8
        }
    }

    companion object {

        internal suspend fun bestEffortSendClose(
            transport: ClipboardSyncTransport,
            timeoutMs: Long,
            code: SyncCloseCode,
            reason: String,
        ) {
            withTimeoutOrNull(timeoutMs) {
                runCatching {
                    transport.writeFrame(SyncFrame.headOnly(SyncFrameHead.Close(code, reason)))
                }
            }
        }

        internal fun mapRemoteCloseOutcome(
            diagnostics: DiagnosticRecorder,
            sessionId: String,
            deviceId: String,
            head: SyncFrameHead.Close,
            wasActive: Boolean,
            opId: String,
        ): SyncAttachOutcome {
            diagnostics.record(
                level = DiagnosticLevel.INFO,
                stage = DiagnosticStage.CLIPBOARD,
                event = "sync.remote_close",
                opId = opId,
                sessionId = sessionId,
                deviceId = deviceId,
                fields = mapOf(
                    "closeCode" to head.closeCode.wireName,
                    "reason" to (head.closeReason ?: "none"),
                ),
            )
            val errorKind = if (head.closeCode.framingError) DiagnosticErrorKind.PROTOCOL_FRAMING else null
            return if (head.closeCode.preventsAutomaticResume) {
                SyncAttachOutcome.FatalClose(
                    closeCode = head.closeCode,
                    errorKind = errorKind,
                    errorMessage = head.closeReason,
                )
            } else {
                SyncAttachOutcome.Retryable(
                    wasActive = wasActive,
                    closeCode = head.closeCode,
                    errorKind = errorKind,
                    errorMessage = head.closeReason,
                )
            }
        }
    }
}
