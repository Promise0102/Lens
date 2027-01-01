package com.doraemon.windsend.protocol.sync

import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.RustProtocol

enum class SyncQueueRejectionKind {
    UNSUPPORTED_PAYLOAD_KIND,
    PAYLOAD_TOO_LARGE,
    PENDING_EVENT_LIMIT_EXCEEDED,
    PENDING_BYTES_LIMIT_EXCEEDED,
    PENDING_IMAGE_BYTES_LIMIT_EXCEEDED,
}

data class SyncQueueLimits(
    val maxPendingEvents: Int = DEFAULT_MAX_PENDING_EVENTS,
    val maxPendingBytes: Int = DEFAULT_MAX_PENDING_BYTES,
    val maxPendingImageBytes: Int = DEFAULT_MAX_PENDING_IMAGE_BYTES,
) {
    init {
        require(maxPendingEvents > 0) { "maxPendingEvents must be > 0" }
        require(maxPendingBytes > 0) { "maxPendingBytes must be > 0" }
        require(maxPendingImageBytes > 0) { "maxPendingImageBytes must be > 0" }
    }

    companion object {
        const val DEFAULT_MAX_PENDING_EVENTS: Int = 100
        const val DEFAULT_MAX_PENDING_BYTES: Int = 32 * 1024 * 1024
        const val DEFAULT_MAX_PENDING_IMAGE_BYTES: Int = 20 * 1024 * 1024
    }
}

class SyncOutboundEntry(
    val sessionId: String,
    val eventId: Long,
    val payload: ClipboardPayload,
    val fingerprint: ClipboardFingerprint,
    val source: ClipboardObservationSource,
    val createdAtEpochMs: Long,
    bodyBytes: ByteArray,
) {
    val bodyBytes: ByteArray = bodyBytes.copyOf()
    val payloadKind: ClipboardPayloadKind get() = payload.kind
    val bodyLength: Int get() = bodyBytes.size
    val isImage: Boolean get() = payloadKind == ClipboardPayloadKind.IMAGE_PNG

    fun toEventFrame(): SyncFrame {
        return SyncFrame(
            head = SyncFrameHead.Event(
                eventId = eventId,
                payloadKind = payloadKind,
                bodyLen = bodyLength,
            ),
            body = bodyBytes,
        )
    }
}

sealed interface SyncQueueEnqueueResult {
    data class Accepted(val entry: SyncOutboundEntry) : SyncQueueEnqueueResult
    data class Rejected(val kind: SyncQueueRejectionKind, val message: String) : SyncQueueEnqueueResult
}

/**
 * Bounded per-session unacknowledged outbound replay queue matching `windSend-rs/src/sync/session_state.rs`.
 */
class SyncOutboundQueue(
    val sessionId: String,
    private val limits: SyncQueueLimits = SyncQueueLimits(),
) {
    private val pending = ArrayDeque<SyncOutboundEntry>()
    // Assigned ID, cumulative ACK, pending bytes, pending image bytes.
    private var counters = LongArray(4)

    @Synchronized
    fun ackUpTo(): Long = counters[1]

    @Synchronized
    fun lastAssignedEventId(): Long = counters[0]

    @Synchronized
    fun pendingCount(): Int = pending.size

    @Synchronized
    fun pendingBytes(): Int = counters[2].toInt()

    @Synchronized
    fun pendingImageBytes(): Int = counters[3].toInt()

    @Synchronized
    fun replayRequirements(): ReplayRequirements {
        if (pending.isEmpty()) return ReplayRequirements.Empty
        val kinds = LinkedHashSet<ClipboardPayloadKind>(2)
        var maxBytes = 0
        for (entry in pending) {
            kinds.add(entry.payloadKind)
            if (entry.bodyLength > maxBytes) {
                maxBytes = entry.bodyLength
            }
        }
        return ReplayRequirements(payloadKinds = kinds, maxBodyBytes = maxBytes)
    }

    @Synchronized
    fun enqueue(
        snapshot: ClipboardSnapshot,
        capabilities: SyncCapabilities,
    ): SyncQueueEnqueueResult {
        val kind = snapshot.payload.kind
        if (!capabilities.supportsPayloadKind(kind)) {
            return SyncQueueEnqueueResult.Rejected(
                kind = SyncQueueRejectionKind.UNSUPPORTED_PAYLOAD_KIND,
                message = "Negotiated capabilities do not support ${kind.wireName}",
            )
        }

        val encoded = ClipboardPayloadCodec.encodeBody(snapshot.payload)
        val next = counters.copyOf()
        val result = RustProtocol.enqueue(
            next, encoded.size, kind == ClipboardPayloadKind.IMAGE_PNG, capabilities.maxBodyBytes,
            limits.maxPendingEvents, limits.maxPendingBytes, limits.maxPendingImageBytes,
        )
        if (result < 0) {
            val rejection = when (result) {
                -2L -> SyncQueueRejectionKind.PAYLOAD_TOO_LARGE to
                    "Payload size ${encoded.size} exceeds negotiated maxBodyBytes ${capabilities.maxBodyBytes}"
                -3L -> SyncQueueRejectionKind.PENDING_EVENT_LIMIT_EXCEEDED to
                    "Unacknowledged outbound queue reached limit (${limits.maxPendingEvents})"
                -4L -> SyncQueueRejectionKind.PENDING_BYTES_LIMIT_EXCEEDED to
                    "Unacknowledged outbound bytes would exceed ${limits.maxPendingBytes}"
                -5L -> SyncQueueRejectionKind.PENDING_IMAGE_BYTES_LIMIT_EXCEEDED to
                    "Unacknowledged outbound image bytes would exceed ${limits.maxPendingImageBytes}"
                else -> error("Invalid queue result")
            }
            return SyncQueueEnqueueResult.Rejected(rejection.first, rejection.second)
        }

        val entry = SyncOutboundEntry(
            sessionId = sessionId,
            eventId = result,
            payload = snapshot.payload,
            fingerprint = snapshot.fingerprint,
            source = snapshot.source,
            createdAtEpochMs = snapshot.observedAtEpochMs,
            bodyBytes = encoded,
        )
        pending.addLast(entry)
        counters = next
        return SyncQueueEnqueueResult.Accepted(entry)
    }

    @Synchronized
    fun pruneAckedUpTo(ackUpTo: Long): Boolean {
        val lastAssigned = lastAssignedEventId()
        // Negative lengths denote images. Zero-length entries consume only the event quota.
        val sizes = LongArray(pending.size) { i ->
            val item = pending[i]
            if (item.isImage) -item.bodyLength.toLong() else item.bodyLength.toLong()
        }
        val count = RustProtocol.prune(counters, ackUpTo, sizes)
        if (count < 0) {
            throw ProtocolException.Framing(
                "Peer ackUpTo ($ackUpTo) exceeds largest assigned outbound event ($lastAssigned)",
            )
        }
        repeat(count) { pending.removeFirst() }
        return count > 0
    }

    @Synchronized
    internal fun nextAfter(sent: Long): SyncOutboundEntry? = pending.firstOrNull { it.eventId > sent }

    @Synchronized
    fun pendingEntriesAfter(lastSentEventId: Long): List<SyncOutboundEntry> {
        if (pending.isEmpty()) return emptyList()
        return pending.filter { it.eventId > lastSentEventId }
    }
}
