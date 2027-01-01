package com.doraemon.windsend.protocol.client

import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.protocol.PathInfo
import com.doraemon.windsend.protocol.PathType
import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.ProtocolException.UnconfirmedClipboardWrite
import com.doraemon.windsend.protocol.RouteAction
import com.doraemon.windsend.protocol.RouteDataType
import com.doraemon.windsend.protocol.RouteRequestHead
import com.doraemon.windsend.protocol.RouteResponseHead
import com.doraemon.windsend.protocol.SetRelayServerRequest
import com.doraemon.windsend.protocol.UploadOperationInfo
import com.doraemon.windsend.protocol.UploadType
import com.doraemon.windsend.protocol.WireFrameCodec
import com.doraemon.windsend.protocol.crypto.AesGcmCipher
import com.doraemon.windsend.protocol.crypto.AuthHeaderGenerator
import com.doraemon.windsend.protocol.io.ByteArrayByteSink
import com.doraemon.windsend.protocol.io.ByteArrayByteSource
import com.doraemon.windsend.protocol.io.PositionedByteSink
import com.doraemon.windsend.protocol.io.PositionedByteSource
import com.doraemon.windsend.protocol.tls.TransportConnection
import com.doraemon.windsend.protocol.transfer.ConnectionMode
import com.doraemon.windsend.protocol.transfer.DownloadDestinationFactory
import com.doraemon.windsend.protocol.transfer.DownloadFileEntry
import com.doraemon.windsend.protocol.transfer.DownloadPlan
import com.doraemon.windsend.protocol.transfer.DownloadTargetBucket
import com.doraemon.windsend.protocol.transfer.FileDownloader
import com.doraemon.windsend.protocol.transfer.FileUploader
import com.doraemon.windsend.protocol.transfer.OpenedDownloadTarget
import com.doraemon.windsend.protocol.transfer.OpenedSession
import com.doraemon.windsend.protocol.transfer.SavedDownloadItem
import com.doraemon.windsend.protocol.transfer.SessionConnector
import com.doraemon.windsend.protocol.transfer.UploadPlan
import com.doraemon.windsend.protocol.transfer.UploadReadMode
import com.doraemon.windsend.protocol.transfer.UploadSourceEntry
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.encodeToString
import org.junit.jupiter.api.Test
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.security.cert.X509Certificate
import java.time.Clock
import java.time.Instant
import java.time.ZoneOffset
import java.util.concurrent.atomic.AtomicInteger

/** Exercises the production session through byte streams, with no server, socket or clipboard. */
class MemorySessionTest {
    private val device = "手机📲\t\"\\\u001b"
    private val cipher = AesGcmCipher(ByteArray(32) { it.toByte() })
    private val clock = Clock.fixed(Instant.EPOCH, ZoneOffset.UTC)
    private val auth = AuthHeaderGenerator(cipher, clock)
    private val host = "192.0.2.23"

    private class Port(
        data: ByteArray,
        override val output: ByteArrayOutputStream = ByteArrayOutputStream(),
    ) : TransportConnection {
        override val input = data.inputStream()
        override val peerCertificates = emptyList<X509Certificate>()
        override val sniHost: String? = null
        override fun setReadTimeoutMillis(timeoutMs: Int) = Unit
        override fun close() = Unit

        fun sent(action: RouteAction, payload: ByteArray = ByteArray(0)): RouteRequestHead {
            val bytes = output.toByteArray()
            val head = WireFrameCodec.readRequestHead(bytes.inputStream())
            check(head.action == action)
            val reference = ByteArrayOutputStream()
            WireFrameCodec.writeRequestFrame(reference, head, payload)
            check(bytes.contentEquals(reference.toByteArray()))
            output.reset()
            return head
        }
    }

    private fun session(port: Port, name: String = device) =
        WindSendSession(port, name, host, cipher, auth)

    private fun response(
        type: RouteDataType = RouteDataType.TEXT,
        body: ByteArray = ByteArray(0),
        code: Int = 200,
        msg: String = "",
    ): ByteArray {
        val out = ByteArrayOutputStream()
        val head = RouteResponseHead(code, msg, dataType = type, dataLen = body.size.toLong())
        WireFrameCodec.writeResponseFrame(out, head, body)
        return out.toByteArray()
    }

    @Test
    fun consecutiveCallsKeepFrameBoundariesAndTypes() = runBlocking {
        val image = byteArrayOf(0, 1, -1, 2)
        val text = "剪贴板💬\u0000".encodeToByteArray()
        val pong = cipher.encrypt("pong".encodeToByteArray(), auth.generate(host).aad.encodeToByteArray())
        val port = Port(
            response(body = pong) + response() + response(RouteDataType.CLIP_IMAGE, image, msg = "a.png") +
                response(RouteDataType.UNKNOWN, text) + response(RouteDataType.TEXT, text) + response(),
        )
        val rpc = session(port)
        rpc.ping()
        check(port.sent(RouteAction.PING).deviceName == device)
        rpc.pasteText(text.decodeToString())
        port.sent(RouteAction.PASTE_TEXT, text)
        check(rpc.syncClipboard(SyncClipboardInput.Text("")) == SyncClipboardPayload.Image("a.png", image))
        check(port.sent(RouteAction.SYNC_TEXT).syncDataType == RouteDataType.TEXT)
        check(rpc.syncClipboard(SyncClipboardInput.Image(image)) == SyncClipboardPayload.Text(text.decodeToString()))
        check(port.sent(RouteAction.SYNC_TEXT, image).syncDataType == RouteDataType.CLIP_IMAGE)
        check(rpc.copy() == CopyPayload.Text(text.decodeToString()))
        port.sent(RouteAction.COPY)
        val relay = SetRelayServerRequest("example.invalid", enableRelay = true)
        rpc.setRelayServer(relay)
        port.sent(RouteAction.SET_RELAY_SERVER, WireFrameCodec.wireJson.encodeToString(relay).encodeToByteArray())
        rpc.endConnection()
        port.sent(RouteAction.END_CONNECTION)
        check(port.input.available() == 0)
    }

    @Test
    fun uploadDirectoryManifestAndNonAlignedRanges() = runBlocking {
        val bytes = ByteArray(123) { (it * 3).toByte() }
        val slice = bytes.copyOfRange(2, 118)
        val port = Port(response() + response() + response() + response(RouteDataType.BINARY, slice))
        val rpc = session(port)
        val info = UploadOperationInfo(
            123, 2,
            linkedMapOf("z" to PathInfo("z", PathType.DIR), "b" to PathInfo("a/相片.png", PathType.FILE, 123)),
            listOf("空文件夹", "dir/sub"),
        )
        val id = 0xffff_ffffL
        rpc.sendUploadOperationInfo(id, info)
        val manifest = port.sent(RouteAction.PASTE_FILE, WireFrameCodec.wireJson.encodeToString(info).encodeToByteArray())
        check(manifest.uploadType == UploadType.UPLOAD_INFO && manifest.opID == id)
        val source = ByteArrayByteSource(bytes)
        val scratch = ByteArray(11)
        var written = 0
        rpc.uploadFilePart(id, 23, "a/相片.png", 123, 2, 118, source, scratch) { written += it }
        val file = port.sent(RouteAction.PASTE_FILE, slice)
        check(written == slice.size && file.uploadType == UploadType.FILE)
        check(file.start == 2L && file.end == 118L && file.fileID == 23L && file.fileSize == 123L)
        rpc.uploadFilePart(id, 1, "zero", 0, 0, 0, ByteArrayByteSource(ByteArray(0)), scratch)
        check(port.sent(RouteAction.PASTE_FILE).dataLen == 0L)
        val path = "C:\\共享\\图片📁\\a.png"
        val sink = ByteArrayByteSink(123)
        rpc.downloadFilePart(path, 2, 118, sink, scratch)
        val download = port.sent(RouteAction.DOWNLOAD)
        check(download.path == path && download.dataLen == 0L && download.start == 2L && download.end == 118L)
        check(sink.toByteArray().contentEquals(ByteArray(2) + slice + ByteArray(5)))
    }

    @Test
    fun uploaderAdjustsLiveSizeAndDownloaderDefersEmptyTargets() = runBlocking {
        val content = ByteArray(73) { it.toByte() }
        val upload = Port(response() + response())
        val entry = UploadSourceEntry("dir/a.bin", "a.bin", 80, UploadReadMode.MEMORY) {
            ByteArrayByteSource(content)
        }
        val uploadPlan = UploadPlan(listOf(entry), listOf("empty"))
        val uploadResult = FileUploader(DiagnosticRecorder(), streamBufferBytes = 7).upload(
            uploadPlan, "fixture", SessionConnector { OpenedSession(session(upload), ConnectionMode.DIRECT) }, 1,
        )
        check(uploadResult.fileCount == 1 && uploadResult.totalBytes == 73L && uploadResult.allZeroCopy)
        val requests = upload.output.toByteArray().inputStream()
        val manifest = WireFrameCodec.readRequestHead(requests)
        val expected = WireFrameCodec.wireJson.encodeToString(uploadPlan.toOperationInfo()).encodeToByteArray()
        check(manifest.uploadType == UploadType.UPLOAD_INFO && manifest.dataLen == expected.size.toLong())
        check(requests.readNBytes(expected.size).contentEquals(expected))
        val file = WireFrameCodec.readRequestHead(requests)
        check(file.fileSize == 73L && file.dataLen == 73L && file.opID == manifest.opID)
        check(requests.readBytes().contentEquals(content))

        val first = DownloadFileEntry("remote", "file", "dir", 73, DownloadTargetBucket.FILES)
        val empty = first.copy(remotePath = "remote2", fileName = "zero", sizeBytes = 0)
        val downloadPlan = DownloadPlan(listOf(empty, first), listOf("empty", "dir"))
        val sinks = linkedMapOf<String, ByteArrayByteSink>()
        val destination = object : DownloadDestinationFactory {
            override suspend fun createDirectory(relativePath: String): Boolean {
                check(relativePath == "empty" && sinks.size == 2 && sinks.values.all { it.isCommitted })
                return false
            }

            override suspend fun openFileSink(entry: DownloadFileEntry): OpenedDownloadTarget {
                val sink = ByteArrayByteSink(entry.sizeBytes.toInt())
                sinks[entry.fileName] = sink
                val desc = SavedDownloadItem(
                    entry.fileName, entry.relativePath, entry.sizeBytes, entry.bucket, "memory", "application/octet-stream",
                )
                return OpenedDownloadTarget(sink, desc)
            }
        }
        suspend fun download(data: ByteArray) = FileDownloader(DiagnosticRecorder(), streamBufferBytes = 9).download(
            downloadPlan, "fixture", SessionConnector { OpenedSession(session(Port(data)), ConnectionMode.DIRECT) },
            destination, 1,
        )
        val encoded = response(RouteDataType.BINARY, content)
        check(runCatching { download(encoded.copyOf(encoded.size - 1)) }.exceptionOrNull() is ProtocolException)
        check(sinks.keys.toList() == listOf("file") && sinks.getValue("file").isAborted)
        sinks.clear()
        val result = download(encoded)
        check(sinks.keys.toList() == listOf("file", "zero"))
        check(sinks.getValue("file").toByteArray().contentEquals(content))
        check(result.fileCount == 2 && result.createdDirectoryCount == 1 && result.skippedEmptyDirectoryCount == 1)
    }

    @Test
    fun mixedUploadsShareDescriptorsAndHonorLiveSizeAndSeekability() = runBlocking {
        val ports = mutableListOf<Port>()
        val active = AtomicInteger()
        val sizes = listOf(0, 2, 19, 13, 15, 1, 9)
        val bodies = sizes.map { size -> ByteArray(size) { it.toByte() } }
        val entries = sizes.mapIndexed { index, size ->
            val mode = if (index == 4) UploadReadMode.SEQUENTIAL_STREAM else UploadReadMode.MEMORY
            UploadSourceEntry("file$index", "file$index", if (index == 2) 21L else size.toLong(), mode) {
                check(active.incrementAndGet() <= 3)
                object : PositionedByteSource by ByteArrayByteSource(bodies[index]) {
                    override val supportsRandomAccess = index != 3 && index != 4
                    override fun close() { active.decrementAndGet() }
                }
            }
        }
        val connector = SessionConnector {
            val port = Port(ByteArrayOutputStream().apply { repeat(20) { write(response()) } }.toByteArray())
            ports.add(port)
            OpenedSession(session(port), ConnectionMode.DIRECT)
        }
        val result = FileUploader(DiagnosticRecorder(), minPartBytes = 4, streamBufferBytes = 3)
            .upload(UploadPlan(entries), "fixture", connector, 3)
        check(result.totalBytes == sizes.sum().toLong() && active.get() == 0 && ports.size in 1..3)
        val heads = mutableListOf<RouteRequestHead>()
        for (port in ports) {
            val input = port.output.toByteArray().inputStream()
            while (input.available() > 0) {
                val head = WireFrameCodec.readRequestHead(input)
                val payload = input.readNBytes(head.dataLen.toInt())
                if (head.uploadType != UploadType.FILE) continue
                val index = entries.indexOfFirst { it.relativePath == head.path }
                check(head.fileSize == sizes[index].toLong())
                check(payload.contentEquals(bodies[index].copyOfRange(head.start.toInt(), head.end.toInt())))
                heads.add(head)
            }
        }
        check(heads.map { it.fileID }.distinct().size == sizes.size)
        for ((index, entry) in entries.withIndex()) {
            val parts = heads.filter { it.path == entry.relativePath }.sortedBy { it.start }
            check(parts.size == listOf(1, 1, 3, 1, 1, 1, 2)[index])
            check(parts.map { it.fileID }.distinct().size == 1)
            check(parts.first().start == 0L && parts.last().end == sizes[index].toLong())
            check(parts.zipWithNext().all { (left, right) -> left.end == right.start })
        }
    }

    private class MemoryDestination(
        val sink: PositionedByteSink,
    ) : DownloadDestinationFactory {
        val opened = mutableListOf<String>()
        override suspend fun createDirectory(relativePath: String) = error("unexpected directory")
        override suspend fun openFileSink(entry: DownloadFileEntry): OpenedDownloadTarget {
            opened.add(entry.fileName)
            val item = SavedDownloadItem(
                entry.fileName, entry.relativePath, entry.sizeBytes, entry.bucket, "memory", "application/octet-stream",
            )
            return OpenedDownloadTarget(sink, item)
        }
    }

    private val sharedFile = DownloadFileEntry("remote", "file", "", 12, DownloadTargetBucket.FILES)
    private val emptyFile = sharedFile.copy(remotePath = "empty", fileName = "zero", sizeBytes = 0)

    @Test
    fun failedCommitAbortsOnceAndClosesSharedDescriptors() = runBlocking {
        for (size in listOf(0, 4, 12)) {
            val calls = mutableListOf<String>()
            val destination = MemoryDestination(object : PositionedByteSink by ByteArrayByteSink(size) {
                override fun commit() { calls.add("commit"); throw IOException("commit") }
                override fun abort() { calls.add("abort") }
                override fun close() { calls.add("close") }
            })
            val frame = response(RouteDataType.BINARY, ByteArray(4))
            val connector = SessionConnector {
                check(size > 0)
                OpenedSession(session(Port(frame + frame + frame)), ConnectionMode.DIRECT)
            }
            val plan = DownloadPlan(listOf(sharedFile.copy(sizeBytes = size.toLong())))
            val failure = runCatching {
                FileDownloader(DiagnosticRecorder(), minPartBytes = 4)
                    .download(plan, "fixture", connector, destination, 3)
            }.exceptionOrNull()
            check(failure is ProtocolException.IoSource && failure.cause?.message == "commit")
            val expected = listOf("commit", "abort")
            check(calls == if (size == 12) expected + "close" else expected)
        }
    }

    @Test
    fun cancellationJoinsWorkersBeforeAbortingAndSkipsLocalFiles() = runBlocking {
        val started = CompletableDeferred<Unit>()
        val calls = mutableListOf<String>()
        val destination = MemoryDestination(object : PositionedByteSink by ByteArrayByteSink(12) {
            override fun commit() { calls.add("commit") }
            override fun abort() { calls.add("abort") }
        })
        val connector = SessionConnector {
            started.complete(Unit)
            try {
                awaitCancellation()
            } finally {
                calls.add("joined")
            }
        }
        withTimeout(5_000) {
            val transfer = launch {
                FileDownloader(DiagnosticRecorder(), minPartBytes = 4)
                    .download(DownloadPlan(listOf(emptyFile, sharedFile)), "fixture", connector, destination, 3)
            }
            started.await()
            transfer.cancelAndJoin()
        }
        check(destination.opened == listOf("file"))
        check(calls == listOf("joined", "abort"))
    }

    @Test
    fun validationFailuresNeverWriteOrImplyDelivery() = runBlocking {
        val port = Port(ByteArray(0))
        val rpc = session(port)
        val src = ByteArrayByteSource(ByteArray(1))
        val buf = ByteArray(2)
        for (id in listOf(0L, -1L, 0x1_0000_0000L)) {
            check(runCatching { rpc.sendUploadOperationInfo(id, UploadOperationInfo(0, 0)) }
                .exceptionOrNull() is IllegalArgumentException)
            check(runCatching { rpc.uploadFilePart(1, id, "x", 1, 0, 1, src, buf) }
                .exceptionOrNull() is IllegalArgumentException)
        }
        check(runCatching { rpc.uploadFilePart(1, 1, "x", 1, 0, 2, src, buf) }
            .exceptionOrNull() is IllegalArgumentException)
        check(runCatching { rpc.downloadFilePart(" ", 0, 1, ByteArrayByteSink(1), buf) }
            .exceptionOrNull() is IllegalArgumentException)
        check(runCatching { session(port, "大".repeat(4000)).pasteText("x") }
            .exceptionOrNull() is ProtocolException.Framing)
        check(port.output.size() == 0)
    }

    @Test
    fun lostAcknowledgementDiffersFromRejectionAndCancellation() = runBlocking {
        val port = Port(response(code = 401) + response(code = 400, msg = "locked"))
        val rpc = session(port)
        check(runCatching { rpc.pasteText("x") }.exceptionOrNull() is ProtocolException.Unauthorized)
        val refused = runCatching { rpc.syncClipboard(SyncClipboardInput.Text("x")) }.exceptionOrNull()
        check(refused is ProtocolException.RequestRejected && refused.message == "locked")
        val lost = runCatching { rpc.syncClipboard(SyncClipboardInput.Image(byteArrayOf(1))) }.exceptionOrNull()
        check(lost is UnconfirmedClipboardWrite && lost.phase == UnconfirmedClipboardWrite.Phase.RESPONSE)
        check(lost.operation == UnconfirmedClipboardWrite.Operation.SWAP)
        val read = runCatching { rpc.syncClipboard(SyncClipboardInput.Text("")) }.exceptionOrNull()
        check(read is ProtocolException && read !is UnconfirmedClipboardWrite)
        for (error in listOf(IOException(), CancellationException())) {
            val failing = Port(ByteArray(0), object : ByteArrayOutputStream() {
                override fun flush(): Unit = throw error
            })
            val failure = runCatching { session(failing).pasteText("") }.exceptionOrNull()
            if (error is CancellationException) {
                check(failure is CancellationException)
            } else {
                check(failure is UnconfirmedClipboardWrite && failure.phase == UnconfirmedClipboardWrite.Phase.WRITE)
                check(failure.operation == UnconfirmedClipboardWrite.Operation.PUSH_TEXT)
            }
        }
    }

    @Test
    fun copyPreservesRemotePathsAndSeparatesEmptyDirectories() = runBlocking {
        val items = """[
          {"path":"C:\\root","size":0,"type":"dir"},
          {"path":"C:\\root","size":0,"type":"dir","savePath":"root"},
          {"path":"empty","size":0,"type":"dir","savePath":"root\\empty"},
          {"path":"..\\a.png","size":5,"type":"file","savePath":"root/../sub"},
          {"path":"D:\\图📁.PNG","size":-1,"type":"file"},
          {"path":"ignored","size":9,"type":"future"}
        ]"""
        val rpc = session(Port(response(RouteDataType.FILES, items.encodeToByteArray())))
        val plan = (rpc.copy() as CopyPayload.Files).plan
        check(plan.files.size == 2 && plan.totalBytes == 5L)
        check(plan.files[0].remotePath == "..\\a.png" && plan.files[0].relativePath == "root/sub/a.png")
        check(plan.files[0].bucket == DownloadTargetBucket.FILES)
        check(plan.files[1].bucket == DownloadTargetBucket.IMAGES && plan.files[1].fileName == "图📁.PNG")
        check(plan.populatedDirectories == listOf("root") && plan.emptyDirectories == listOf("root/empty"))
    }

    @Test
    fun upgradeTransfersOwnershipOnlyAfterEmptySuccess() = runBlocking {
        val port = Port(response(body = byteArrayOf(1)) + response())
        val rpc = session(port)
        check(runCatching { rpc.upgradeToClipboardSync(ConnectionMode.DIRECT) }
            .exceptionOrNull() is ProtocolException.Framing)
        check(!rpc.isClosed)
        port.sent(RouteAction.SUBSCRIBE_CLIPBOARD)
        rpc.upgradeToClipboardSync(ConnectionMode.DIRECT)
        port.sent(RouteAction.SUBSCRIBE_CLIPBOARD)
        check(rpc.isClosed)
    }
}
