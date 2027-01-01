package com.doraemon.windsend.protocol.client

import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.ProtocolException.UnconfirmedClipboardWrite
import com.doraemon.windsend.protocol.RouteResponseHead
import com.doraemon.windsend.protocol.RustProtocol
import com.doraemon.windsend.protocol.WireFrameCodec
import com.doraemon.windsend.protocol.crypto.AuthHeader
import java.io.OutputStream

/** Stable IDs match rpc.rs. Payloads and TLS stay in their original JVM buffers. */
internal enum class Rpc(private val id: Int) {
    PING(1), COPY(2), PASTE(3), SYNC_TEXT(4), SYNC_IMAGE(5), UPLOAD_INFO(6),
    UPLOAD(7), DOWNLOAD(8), RELAY(9), SUBSCRIBE(10), END(11), PAIR(12);

    fun prepare(
        device: String,
        auth: AuthHeader,
        body: ByteArray = ByteArray(0),
        opId: Long = 0,
        fileId: Long = 0,
        size: Long = 0,
        start: Long = 0,
        end: Long = 0,
        path: String = "",
    ): PreparedRpc {
        // Native validates the command and replaces the first three inputs with
        // the response limit, write uncertainty policy and stream byte count.
        val meta = longArrayOf(body.size.toLong(), opId, fileId, size, start, end)
        val bytes = RustProtocol.request(
            id, device.encodeToByteArray(), auth.encryptedTimeIpHex.encodeToByteArray(),
            auth.aad.encodeToByteArray(), path.encodeToByteArray(), meta,
        )
        requireNotNull(bytes) {
            when (meta[0]) {
                -1L -> "opId must be a non-zero unsigned 32-bit integer, got $opId"
                -2L -> "fileId must be a non-zero unsigned 32-bit integer, got $fileId"
                -3L -> if (this == DOWNLOAD) "remotePath must not be blank" else "relativePath must not be blank"
                -4L -> "fileSize must be non-negative, got $size"
                -5L -> if (this == DOWNLOAD) {
                    "Invalid download range [$start, $end)"
                } else {
                    "Invalid part range [$start, $end) for fileSize=$size"
                }
                else -> "Invalid $this request"
            }
        }
        val delivery = when (meta[1]) {
            0L -> null
            1L -> UnconfirmedClipboardWrite.Operation.PUSH_TEXT
            2L -> UnconfirmedClipboardWrite.Operation.SWAP
            else -> error("Invalid delivery policy")
        }
        return PreparedRpc(WireFrameCodec.encodeJsonHeader(bytes), body, meta[0].toInt(), delivery, meta[2])
    }

    fun accept(head: RouteResponseHead): Payload {
        val type = head.dataType.wireName
        return when (RustProtocol.reply(id, head.code, type, head.dataLen)) {
            0 -> Payload.ACK
            1 -> Payload.TEXT
            2 -> Payload.IMAGE
            3 -> Payload.FILES
            -1 -> throw ProtocolException.Unauthorized(head.msg.ifBlank { "Unauthorized (401)" })
            -2 -> throw ProtocolException.RequestRejected(
                statusCode = head.code,
                message = head.msg.ifBlank { "Server rejected request with code ${head.code}" },
            )
            -3 -> throw ProtocolException.PairingRejected(
                statusCode = head.code, message = head.msg.ifBlank { "Pairing is not enabled on remote device" },
            )
            -4 -> throw ProtocolException.PairingRejected(
                statusCode = head.code, message = head.msg.ifBlank { "Pairing rejected with code ${head.code}" },
            )
            -5 -> throw ProtocolException.Framing("Unexpected binary dataType in copy response")
            -6 -> throw ProtocolException.Framing("Unexpected dataType '$type' in syncClipboard response")
            -7 -> throw ProtocolException.Framing(
                "subscribeClipboard transport upgrade must not include a response body (dataLen=${head.dataLen})",
            )
            else -> throw ProtocolException.Framing("Unknown response disposition")
        }
    }
}

internal enum class Payload { ACK, TEXT, IMAGE, FILES }

internal class PreparedRpc(
    val header: ByteArray,
    private val body: ByteArray,
    val maxBody: Int,
    val uncertainWrite: UnconfirmedClipboardWrite.Operation?,
    val rangeLength: Long,
) {
    fun writeTo(output: OutputStream) {
        check(RustProtocol.sendRpc(output, header, body)) { "Invalid RPC output" }
    }
}
