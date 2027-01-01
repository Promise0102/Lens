package com.doraemon.windsend.protocol.client

import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.ProtocolException.UnconfirmedClipboardWrite
import com.doraemon.windsend.protocol.RouteTransferInfo
import com.doraemon.windsend.protocol.RustProtocol
import com.doraemon.windsend.protocol.SetRelayServerRequest
import com.doraemon.windsend.protocol.UploadOperationInfo
import com.doraemon.windsend.protocol.WireFrameCodec
import com.doraemon.windsend.protocol.WireResponseFrame
import com.doraemon.windsend.protocol.crypto.AesGcmCipher
import com.doraemon.windsend.protocol.crypto.AuthHeader
import com.doraemon.windsend.protocol.crypto.AuthHeaderGenerator
import com.doraemon.windsend.protocol.io.PositionedByteSink
import com.doraemon.windsend.protocol.io.PositionedByteSource
import com.doraemon.windsend.protocol.sync.ClipboardSyncTransport
import com.doraemon.windsend.protocol.sync.StreamClipboardSyncTransport
import com.doraemon.windsend.protocol.tls.TransportConnection
import com.doraemon.windsend.protocol.transfer.ConnectionMode
import com.doraemon.windsend.protocol.transfer.DownloadPlan
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.encodeToString
import java.io.Closeable
import java.io.IOException
import java.net.SocketTimeoutException
import java.nio.charset.StandardCharsets
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.SSLException
import javax.net.ssl.SSLHandshakeException
import javax.net.ssl.SSLPeerUnverifiedException

/**
 * Persistent authenticated WindSend session over an already-established pinned TLS connection.
 *
 * `windSend-rs` keeps a TLS stream open in a loop serving multiple sequential requests until EOF
 * or `endConnection`. Modeling this reusable session separately from single-shot [WindSendClient]
 * helpers lets future connection pooling (chunked file transfer) reuse the exact same wire logic.
 */
class WindSendSession(
    private val connection: TransportConnection,
    private val localDeviceName: String,
    private val targetIp: String,
    private val cipher: AesGcmCipher,
    private val authGenerator: AuthHeaderGenerator,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
) : Closeable {
    private val closed = AtomicBoolean(false)

    val isClosed: Boolean
        get() = closed.get()

    val sniHost: String?
        get() = connection.sniHost

    suspend fun ping(readTimeoutMs: Int = ClientTimeouts.DEFAULT_PROBE_TIMEOUT_MS) {
        val auth = authGenerator.generate(targetIp)
        val response = exchange(Rpc.PING, readTimeoutMs, auth = auth)
        val decrypted = cipher.decrypt(
            packet = response.body,
            aad = auth.aad.toByteArray(StandardCharsets.UTF_8),
        )
        val pongText = String(decrypted, StandardCharsets.UTF_8)
        if (pongText != EXPECTED_PONG) {
            throw ProtocolException.Framing("Unexpected ping challenge response: '$pongText'")
        }
    }

    // Stay on the session worker through decoding and planning. Returning the raw frame to
    // the caller would put work proportional to the file count back on the UI thread.
    suspend fun copy(
        readTimeoutMs: Int = ClientTimeouts.DEFAULT_READ_TIMEOUT_MS,
    ): CopyPayload = withContext(ioDispatcher) {
        val response = exchange(Rpc.COPY, readTimeoutMs)
        when (response.payload) {
            Payload.TEXT -> CopyPayload.Text(String(response.body, StandardCharsets.UTF_8))
            Payload.IMAGE -> CopyPayload.Image(response.head.msg, response.body)
            Payload.FILES -> {
                val jsonText = String(response.body, StandardCharsets.UTF_8)
                val items = try {
                    WireFrameCodec.wireJson.decodeFromString<List<RouteTransferInfo>>(jsonText)
                } catch (err: IllegalArgumentException) {
                    throw ProtocolException.Framing("Malformed copy files metadata JSON", err)
                }
                ensureActive()
                CopyPayload.Files(
                    plan = DownloadPlan.fromServerItems(items),
                    reportedTotalBytes = response.head.totalFileSize,
                )
            }

            Payload.ACK -> throw ProtocolException.Framing("Missing copy response type")
        }
    }

    suspend fun pasteText(
        text: String,
        readTimeoutMs: Int = ClientTimeouts.DEFAULT_READ_TIMEOUT_MS,
    ) {
        exchange(Rpc.PASTE, readTimeoutMs, text.toByteArray(StandardCharsets.UTF_8))
    }

    suspend fun syncClipboard(
        input: SyncClipboardInput,
        readTimeoutMs: Int = ClientTimeouts.DEFAULT_READ_TIMEOUT_MS,
    ): SyncClipboardPayload {
        val response = when (input) {
            is SyncClipboardInput.Text -> exchange(Rpc.SYNC_TEXT, readTimeoutMs, input.text.encodeToByteArray())
            is SyncClipboardInput.Image -> exchange(Rpc.SYNC_IMAGE, readTimeoutMs, input.imageBytes)
        }
        return when (response.payload) {
            Payload.IMAGE -> SyncClipboardPayload.Image(response.head.msg, response.body)
            Payload.TEXT -> SyncClipboardPayload.Text(String(response.body, StandardCharsets.UTF_8))
            else -> throw ProtocolException.Framing("Missing sync response type")
        }
    }

    /**
     * Announces an upcoming multi-file/directory upload batch (`uploadType = uploadInfo`) and
     * creates any empty directories declared in [info] on the remote peer.
     */
    suspend fun sendUploadOperationInfo(
        opId: Long,
        info: UploadOperationInfo,
        readTimeoutMs: Int = ClientTimeouts.DEFAULT_READ_TIMEOUT_MS,
    ) {
        val paths = info.uploadPaths?.let { map ->
            val fields = Array(map.size * 4) { "" }
            var i = 0
            for ((key, entry) in map) {
                fields[i++] = key
                fields[i++] = entry.path
                fields[i++] = entry.type.wireName
                fields[i++] = entry.size?.toString().orEmpty()
            }
            fields
        }
        val payload = RustProtocol.uploadInfo(
            info.filesSizeInThisOp, info.filesCountInThisOp, paths, info.emptyDirs?.toTypedArray(),
        ) ?: throw ProtocolException.Framing("Unable to encode upload operation")
        exchange(Rpc.UPLOAD_INFO, readTimeoutMs, payload, opId = opId)
    }

    /**
     * Streams a single file range `[start, end)` directly from [source] over TLS using a
     * caller-owned reusable [buffer], matching `windSend-rs/src/route/paste.rs::paste_file_handler`
     * (including `start == 0 && end == 0` for 0-byte files).
     */
    suspend fun uploadFilePart(
        opId: Long,
        fileId: Long,
        relativePath: String,
        fileSize: Long,
        start: Long,
        end: Long,
        source: PositionedByteSource,
        buffer: ByteArray,
        readTimeoutMs: Int = ClientTimeouts.DEFAULT_TRANSFER_READ_TIMEOUT_MS,
        onBytesWritten: (Int) -> Unit = {},
    ) {
        val request = Rpc.UPLOAD.prepare(
            localDeviceName, authGenerator.generate(targetIp), opId = opId, fileId = fileId,
            size = fileSize, start = start, end = end, path = relativePath,
        )

        // Closing TLS cannot unblock a provider pipe. Shared channels must outlive all their workers.
        val exclusiveSource = source.takeUnless { it.supportsRandomAccess }
        val response = runCancellableIo(readTimeoutMs, closeOnCancel = exclusiveSource) { checkActive ->
            WireFrameCodec.streamRange(
                connection.output, fileId, source, start, request.rangeLength, buffer, onBytesWritten, checkActive,
            ) { request.header }
            WireFrameCodec.readResponseFrame(connection.input, request.maxBody)
        }
        Rpc.UPLOAD.accept(response.head)
    }

    /**
     * Streams a single remote file range `[start, end)` directly into [sink] using a caller-owned
     * reusable [buffer], matching `windSend-rs/src/route/copy.rs::download_handler`.
     *
     * Note: [remotePath] must be the exact path returned by `copy()` (preserving Windows `\`
     * separators when talking to a Windows peer) because the server passes `head.path` directly to
     * `tokio::fs::File::open`.
     */
    suspend fun downloadFilePart(
        remotePath: String,
        start: Long,
        end: Long,
        sink: PositionedByteSink,
        buffer: ByteArray,
        readTimeoutMs: Int = ClientTimeouts.DEFAULT_TRANSFER_READ_TIMEOUT_MS,
        onBytesWritten: (Int) -> Unit = {},
    ) {
        val request = Rpc.DOWNLOAD.prepare(
            localDeviceName, authGenerator.generate(targetIp), start = start, end = end, path = remotePath,
        )
        require(buffer.isNotEmpty()) { "Streaming scratch buffer must not be empty" }
        val head = runCancellableIo(readTimeoutMs) { checkActive ->
            checkActive()
            request.writeTo(connection.output)
            WireFrameCodec.readResponseHeadAndStreamBody(
                input = connection.input,
                expectedBytes = request.rangeLength,
                sink = sink,
                startPosition = start,
                buffer = buffer,
                onBytesWritten = onBytesWritten,
                checkActive = checkActive,
            )
        }
        Rpc.DOWNLOAD.accept(head)
    }

    /**
     * Pushes relay server configuration to desktop `windSend-rs` (`setRelayServer`).
     */
    suspend fun setRelayServer(
        request: SetRelayServerRequest,
        readTimeoutMs: Int = ClientTimeouts.DEFAULT_READ_TIMEOUT_MS,
    ) {
        exchange(Rpc.RELAY, readTimeoutMs, WireFrameCodec.wireJson.encodeToString(request).encodeToByteArray())
    }

    /**
     * Upgrades this authenticated WindSend router connection into a full-duplex
     * `subscribeClipboard` v1 frame transport (`windSend-rs/src/route/sync_session.rs`).
     *
     * On success, ownership of the underlying TLS [TransportConnection] transfers to the returned
     * [ClipboardSyncTransport] and this [WindSendSession] is marked closed without closing the
     * socket.
     */
    suspend fun upgradeToClipboardSync(
        mode: ConnectionMode,
        readTimeoutMs: Int = ClientTimeouts.DEFAULT_READ_TIMEOUT_MS,
    ): ClipboardSyncTransport {
        exchange(Rpc.SUBSCRIBE, readTimeoutMs)
        closed.set(true)
        return StreamClipboardSyncTransport(
            connection = connection,
            mode = mode,
            ioDispatcher = ioDispatcher,
        )
    }

    /**
     * Signals orderly tunnel close (`endConnection`). The server closes the router loop without
     * returning a response frame.
     */
    suspend fun endConnection(writeTimeoutMs: Int = ClientTimeouts.DEFAULT_PROBE_TIMEOUT_MS) {
        val request = Rpc.END.prepare(localDeviceName, authGenerator.generate(targetIp))
        // Socket.soTimeout only bounds blocking reads; enforce an explicit coroutine timeout so
        // runCancellableIo closes a half-open or backpressured relay socket promptly even inside
        // NonCancellable teardown blocks.
        val finished = withTimeoutOrNull(writeTimeoutMs.toLong().coerceAtLeast(1L)) {
            runCancellableIo(writeTimeoutMs) {
                request.writeTo(connection.output)
            }
            true
        }
        if (finished != true) {
            throw ProtocolException.Timeout("Timed out sending endConnection after ${writeTimeoutMs}ms")
        }
    }

    override fun close() {
        if (closed.compareAndSet(false, true)) {
            connection.close()
        }
    }

    private class Reply(frame: WireResponseFrame, val payload: Payload) {
        val head = frame.head
        val body = frame.body
    }

    private suspend fun exchange(
        rpc: Rpc,
        readTimeoutMs: Int,
        body: ByteArray = EMPTY_BYTES,
        opId: Long = 0,
        auth: AuthHeader = authGenerator.generate(targetIp),
    ): Reply {
        val request = rpc.prepare(localDeviceName, auth, body, opId)
        val frame = runCancellableIo(readTimeoutMs) { checkActive ->
            val output = connection.output
            checkActive()
            // A failed TLS write or flush cannot tell us how many bytes reached the peer.
            // A complete rejection (including 401) is classified after this block.
            var phase = UnconfirmedClipboardWrite.Phase.WRITE
            try {
                request.writeTo(output)
                phase = UnconfirmedClipboardWrite.Phase.RESPONSE
                WireFrameCodec.readResponseFrame(connection.input, request.maxBody)
            } catch (err: Exception) {
                val operation = request.uncertainWrite ?: throw err
                throw UnconfirmedClipboardWrite(operation, phase, mapSessionIoError(err))
            }
        }
        return Reply(frame, rpc.accept(frame.head))
    }

    private suspend fun <T> runCancellableIo(
        timeoutMs: Int,
        closeOnCancel: Closeable? = null,
        block: (checkActive: () -> Unit) -> T,
    ): T {
        return runCancellableBlockingIo(
            connection = connection,
            timeoutMs = timeoutMs,
            ioDispatcher = ioDispatcher,
            onCancelledClose = {
                closed.set(true)
                runCatching { closeOnCancel?.close() }
            },
            block = block,
        )
    }

    companion object {
        private const val EXPECTED_PONG: String = "pong"
        private val EMPTY_BYTES = ByteArray(0)
    }
}

internal suspend fun <T> runCancellableBlockingIo(
    connection: TransportConnection,
    timeoutMs: Int,
    ioDispatcher: CoroutineDispatcher,
    onCancelledClose: () -> Unit = {},
    block: (checkActive: () -> Unit) -> T,
): T {
    val completed = AtomicBoolean(false)
    val cancelled = AtomicBoolean(false)
    val checkActive: () -> Unit = {
        if (cancelled.get()) {
            throw CancellationException("WindSend blocking I/O cancelled")
        }
    }
    // Enter ioDispatcher before spawning the UNDISPATCHED cancellation watcher so closing the
    // SSLSocket on coroutine cancellation never runs on Android's Main thread.
    return withContext(ioDispatcher) {
        coroutineScope {
            val cancelWatcher = launch(start = CoroutineStart.UNDISPATCHED) {
                try {
                    awaitCancellation()
                } finally {
                    if (completed.compareAndSet(false, true)) {
                        cancelled.set(true)
                        onCancelledClose()
                        runCatching { connection.close() }
                    }
                }
            }
            try {
                connection.setReadTimeoutMillis(timeoutMs)
                val result = block(checkActive)
                completed.set(true)
                result
            } catch (err: Throwable) {
                currentCoroutineContext().ensureActive()
                throw mapSessionIoError(err)
            } finally {
                completed.set(true)
                cancelWatcher.cancel()
            }
        }
    }
}

internal fun mapSessionIoError(err: Throwable): ProtocolException {
    return when (err) {
        is CancellationException -> throw err
        is ProtocolException -> err
        is SocketTimeoutException -> ProtocolException.Timeout(
            "Timed out waiting for WindSend response",
            err,
        )

        // Post-handshake socket resets / Wi-Fi drops on Android Conscrypt surface as generic
        // SSLException rather than SocketException; only genuine handshake/verification subtypes
        // should report TLS_HANDSHAKE and suppress LAN rediscovery.
        is SSLHandshakeException, is SSLPeerUnverifiedException -> ProtocolException.TlsHandshake(
            "TLS handshake error during session I/O: ${err.message ?: err::class.java.simpleName}",
            err,
        )

        is SSLException -> ProtocolException.NetworkUnreachable(
            "TLS connection lost during WindSend RPC: ${err.message ?: err::class.java.simpleName}",
            err,
        )

        is IOException -> ProtocolException.NetworkUnreachable(
            "Connection lost during WindSend RPC: ${err.message ?: err::class.java.simpleName}",
            err,
        )

        // A local failure after receiving a reply is not evidence of a stale address.
        is Exception -> ProtocolException.UnexpectedSessionFailure(err)
        else -> throw err
    }
}
