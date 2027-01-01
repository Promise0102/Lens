package com.doraemon.windsend.protocol.sync

import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.RustProtocol
import java.io.EOFException
import java.io.InputStream
import java.io.OutputStream

/**
 * Explicit, reflection-free length-prefixed JSON codec for `subscribeClipboard` frames.
 *
 * Uses strict key allow-lists matching `windSend-rs`'s `#[serde(deny_unknown_fields)]` contracts
 * and avoids polymorphic serializer reflection so Release R8 builds stay 100% deterministic.
 */
object SyncFrameCodec {
    private const val LENGTH_PREFIX_BYTES: Int = 4
    private const val PROGRESS_CHUNK_BYTES: Int = 16 * 1024
    private val EMPTY_BYTES = ByteArray(0)

    fun encodeHeadJson(head: SyncFrameHead): String = encodeHead(head).decodeToString()

    fun encodeHeadBytes(head: SyncFrameHead): ByteArray {
        val headJsonBytes = encodeHead(head)
        return RustProtocol.prefixed(headJsonBytes, SyncProtocolConstants.MAX_FRAME_HEAD_BYTES)
            ?: throw ProtocolException.Framing(
                "Sync frame head length ${headJsonBytes.size} outside 1..${SyncProtocolConstants.MAX_FRAME_HEAD_BYTES}",
            )
    }

    fun writeFrame(output: OutputStream, frame: SyncFrame) {
        output.write(encodeHeadBytes(frame.head))
        if (frame.body.isNotEmpty()) {
            output.write(frame.body)
        }
        output.flush()
    }

    /**
     * Reads one [SyncFrame], returning `null` on a clean EOF at frame boundary and invoking
     * [onProgress] on each chunk received so large image frames never trigger peer-silence timeouts.
     */
    fun readFrameOrNull(
        input: InputStream,
        maxBodyBytes: Int = SyncProtocolConstants.DEFAULT_MAX_BODY_BYTES,
        onProgress: () -> Unit = {},
    ): SyncFrame? {
        require(maxBodyBytes >= 0) { "maxBodyBytes must be non-negative, got $maxBodyBytes" }
        val headLenBytes = readExactOrCleanEofAtBoundary(input, LENGTH_PREFIX_BYTES, onProgress)
            ?: return null
        val headLen = RustProtocol.headerLength(headLenBytes, SyncProtocolConstants.MAX_FRAME_HEAD_BYTES)
        if (headLen <= 0) throw ProtocolException.Framing("Invalid sync frame head length")
        val headBytes = readExactWithProgress(input, headLen, onProgress)
        val head = decodeHeadBytes(headBytes)
        if (head.bodyLen > maxBodyBytes) {
            throw ProtocolException.Framing(
                "Sync frame body length ${head.bodyLen} exceeds maxBodyBytes $maxBodyBytes",
            )
        }
        val body = if (head.bodyLen == 0) {
            EMPTY_BYTES
        } else {
            readExactWithProgress(input, head.bodyLen, onProgress)
        }
        return SyncFrame(head = head, body = body)
    }

    fun decodeHeadJson(rawJson: String): SyncFrameHead = decodeHeadBytes(rawJson.encodeToByteArray())

    // The Kotlin models retain the original public API. Rust owns validation, JSON field names,
    // numeric bounds, payload ordering and omission of optional fields. No reflection under R8.
    private fun Set<ClipboardPayloadKind>.mask(): String =
        ((if (ClipboardPayloadKind.TEXT_BUNDLE in this) 1 else 0) or
            (if (ClipboardPayloadKind.IMAGE_PNG in this) 2 else 0)).toString()

    private fun kinds(bits: String): Set<ClipboardPayloadKind> = buildSet {
        val mask = bits.toInt()
        if (mask and 2 != 0) add(ClipboardPayloadKind.IMAGE_PNG)
        if (mask and 1 != 0) add(ClipboardPayloadKind.TEXT_BUNDLE)
    }

    private fun encodeHead(head: SyncFrameHead): ByteArray {
        val fields = buildList {
            add(head.wireKind)
            fun subscription(version: Int, id: String, caps: SyncCapabilities) {
                add(version.toString())
                add(id)
                add(caps.payloadKinds.mask())
                add(caps.htmlMode.wireName)
                add(caps.maxBodyBytes.toString())
            }
            when (head) {
                is SyncFrameHead.Subscribe -> {
                    val request = head.request
                    subscription(head.version, request.sessionId, head.capabilities)
                    if (request is SubscribeRequest.Resume) {
                        add(request.resumeToken)
                        add(request.resumeAckUpTo.toString())
                        add(request.replayRequirements.payloadKinds.mask())
                        add(request.replayRequirements.maxBodyBytes.toString())
                    }
                }
                is SyncFrameHead.SubscribeAck -> {
                    subscription(head.version, head.sessionId, head.capabilities)
                    val accepted = head.accepted
                    add(accepted.resumeToken)
                    if (accepted is SubscribeAccepted.Resume) add(accepted.resumeAckUpTo.toString())
                }
                is SyncFrameHead.Event -> {
                    add(head.eventId.toString())
                    add(head.payloadKind.wireName)
                    add(head.bodyLen.toString())
                }
                is SyncFrameHead.Ack -> add(head.ackUpTo.toString())
                is SyncFrameHead.Close -> {
                    add(head.closeCode.wireName)
                    head.closeReason?.let(::add)
                }
                SyncFrameHead.Heartbeat, SyncFrameHead.HeartbeatAck -> Unit
            }
        }
        return RustProtocol.encodeHeader(fields.toTypedArray())
            ?: throw ProtocolException.Framing("Invalid outbound sync frame")
    }

    fun decodeHeadBytes(headBytes: ByteArray): SyncFrameHead {
        val f = RustProtocol.decodeHeader(headBytes)
            ?: throw ProtocolException.Framing("Malformed sync frame head JSON")
        fun capabilities() = SyncCapabilities(kinds(f[3]), SyncHtmlMode.fromWire(f[4]), f[5].toInt())
        return when (f[0]) {
            SyncFrameHead.KIND_SUBSCRIBE -> {
                val request = if (f.size == 6) SubscribeRequest.Start(f[2]) else SubscribeRequest.Resume(
                    f[2], f[6], f[7].toLong(), ReplayRequirements(kinds(f[8]), f[9].toInt()),
                )
                SyncFrameHead.Subscribe(f[1].toInt(), request, capabilities())
            }
            SyncFrameHead.KIND_SUBSCRIBE_ACK -> {
                val accepted = if (f.size == 7) SubscribeAccepted.Start(f[6])
                    else SubscribeAccepted.Resume(f[6], f[7].toLong())
                SyncFrameHead.SubscribeAck(f[1].toInt(), f[2], accepted, capabilities())
            }
            SyncFrameHead.KIND_EVENT -> SyncFrameHead.Event(f[1].toLong(), ClipboardPayloadKind.fromWire(f[2]), f[3].toInt())
            SyncFrameHead.KIND_ACK -> SyncFrameHead.Ack(f[1].toLong())
            SyncFrameHead.KIND_HEARTBEAT -> SyncFrameHead.Heartbeat
            SyncFrameHead.KIND_HEARTBEAT_ACK -> SyncFrameHead.HeartbeatAck
            SyncFrameHead.KIND_CLOSE -> SyncFrameHead.Close(SyncCloseCode.fromWire(f[1]), f.getOrNull(2))
            else -> throw ProtocolException.Framing("Unexpected sync frame")
        }
    }

    private fun readExactOrCleanEofAtBoundary(
        input: InputStream,
        count: Int,
        onProgress: () -> Unit,
    ): ByteArray? {
        val buffer = ByteArray(count)
        var offset = 0
        while (offset < count) {
            val read = input.read(buffer, offset, count - offset)
            if (read < 0) {
                if (offset == 0) return null
                throw ProtocolException.Framing(
                    "Unexpected EOF while reading sync frame header length ($offset/$count bytes)",
                    EOFException(),
                )
            }
            if (read == 0) continue
            onProgress()
            offset += read
        }
        return buffer
    }

    private fun readExactWithProgress(
        input: InputStream,
        count: Int,
        onProgress: () -> Unit,
    ): ByteArray {
        val buffer = ByteArray(count)
        var offset = 0
        while (offset < count) {
            val chunk = minOf(PROGRESS_CHUNK_BYTES, count - offset)
            val read = input.read(buffer, offset, chunk)
            if (read < 0) {
                throw ProtocolException.Framing(
                    "Unexpected EOF while reading sync frame ($offset/$count bytes)",
                    EOFException(),
                )
            }
            if (read == 0) continue
            onProgress()
            offset += read
        }
        return buffer
    }
}
