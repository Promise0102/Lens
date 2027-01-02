package com.doraemon.windsend.sync

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.util.AtomicFile
import android.webkit.MimeTypeMap
import androidx.annotation.RequiresApi
import androidx.core.content.FileProvider
import com.doraemon.windsend.WindSendApplication
import com.doraemon.windsend.protocol.device.DeviceProfile
import java.io.*
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.Socket
import java.nio.file.FileAlreadyExistsException
import java.nio.file.Files
import java.security.KeyStore
import java.security.SecureRandom
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.util.concurrent.atomic.AtomicReference
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.TrustManagerFactory
import kotlin.coroutines.CoroutineContext
import kotlin.random.Random
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withTimeoutOrNull
import org.json.JSONObject

internal class LumaDropReceiver(
    context: Context,
    private val profile: () -> DeviceProfile?,
    private val onReceived: (String) -> Unit,
    private val onConnected: (Boolean) -> Unit,
    private val onNotice: (String, String) -> Unit,
    private val filesOnly: Boolean = false,
    private val onRetry: () -> Unit = {},
) {
    private val app = context.applicationContext
    private val stopped = CompletableDeferred<Unit>()
    private val active = AtomicReference<Socket?>(null)
    private val install by lazy { installationId() }

    fun close() {
        stopped.complete(Unit)
        runCatching { active.getAndSet(null)?.close() }
    }

    suspend fun run() = withDropCancellation(::close) {
        var backoff = 1_000L
        while (!stopped.isCompleted) {
            currentCoroutineContext().ensureActive()
            try {
                val peer = profile()
                val addr = peer?.dropAddress()
                if (peer != null && addr != null) {
                    val raw = Socket(Proxy.NO_PROXY)
                    active.set(raw)
                    raw.use {
                        checkActive(peer)
                        raw.connect(InetSocketAddress(addr, PORT), 5_000)
                        raw.soTimeout = 10_000
                        verifiedTls(raw, peer).use { tls ->
                            val io = AndroidIo(peer, tls, currentCoroutineContext()) { backoff = 1_000L }
                            val key = peer.secretKeyHex.toByteArray()
                            try {
                                DropProtocol.receive(filesOnly, key, install, Build.MODEL.orEmpty().toByteArray(), io)
                            } finally {
                                key.fill(0)
                            }
                        }
                    }
                }
            } catch (cancel: CancellationException) {
                throw cancel
            } catch (_: Exception) {
                // Fail closed. Never log secrets, server details or file names.
            } finally {
                runCatching { active.getAndSet(null)?.close() }
            }
            if (stopped.isCompleted) break
            onRetry()
            withTimeoutOrNull(backoff + Random.nextLong(backoff / 5 + 1)) { stopped.await() }
            backoff = DropProtocol.nextRetry(filesOnly, backoff)
        }
    }

    private suspend fun checkActive(peer: DeviceProfile) {
        currentCoroutineContext().ensureActive()
        if (stopped.isCompleted) throw IOException()
        val now = profile() ?: throw IOException()
        if (!now.matchesDrop(peer)) throw IOException()
    }

    private fun verifiedTls(raw: Socket, peer: DeviceProfile): SSLSocket {
        val ca = peer.trustedCertificatePem.byteInputStream().use {
            CertificateFactory.getInstance("X.509").generateCertificate(it) as X509Certificate
        }
        ca.checkValidity()
        require(ca.basicConstraints >= 0)
        val store = KeyStore.getInstance(KeyStore.getDefaultType()).apply {
            load(null, null)
            setCertificateEntry("paired-computer", ca)
        }
        val trust = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm()).apply { init(store) }
        val ssl = SSLContext.getInstance("TLS").apply { init(null, trust.trustManagers, null) }
        val socket = ssl.socketFactory.createSocket(raw, "localhost", PORT, true) as SSLSocket
        try {
            socket.enabledProtocols = socket.supportedProtocols.filter { it == "TLSv1.3" || it == "TLSv1.2" }.toTypedArray()
            socket.sslParameters = socket.sslParameters.apply { endpointIdentificationAlgorithm = "HTTPS" }
            socket.soTimeout = 10_000
            socket.startHandshake()
            val leaf = socket.session.peerCertificates.first() as X509Certificate
            leaf.checkValidity()
            require(leaf.subjectAlternativeNames?.any {
                it.size >= 2 && it[0] == 2 && (it[1] as? String).equals("localhost", true)
            } == true)
            return socket
        } catch (e: Exception) {
            runCatching { socket.close() }
            throw e
        }
    }

    // Android retains the verified TLS socket, the coroutine lifetime and OS
    // handles. Rust drives authentication, framing, writes, commits and aborts.
    private inner class AndroidIo(
        private val peer: DeviceProfile,
        private val tls: SSLSocket,
        private val context: CoroutineContext,
        private val resetRetry: () -> Unit,
    ) : DropIo {
        private val input = tls.inputStream.buffered(32 * 1024)
        private val output = tls.outputStream
        private var stream: FileOutputStream? = null
        private var row: Uri? = null
        private var temp: File? = null
        private var saved = ""
        private val history = LensIncomingHistory(
            peer.id, peer.name,
            recorder = { (app as WindSendApplication).appGraph.transferHistory },
            nextOperationId = { (app as WindSendApplication).appGraph.diagnostics.nextOperationId() },
        )

        private fun checkRunning() {
            context.ensureActive()
            if (stopped.isCompleted) throw IOException()
        }

        override fun active() {
            checkRunning()
            if (profile()?.matchesDrop(peer) != true) throw IOException()
        }

        override fun read(buffer: ByteArray, offset: Int, count: Int): Int {
            checkRunning()
            return input.read(buffer, offset, count).also { if (it <= 0) throw EOFException() }
        }

        override fun send(packet: ByteArray) {
            output.write(packet)
            output.flush()
        }

        override fun connected() {
            resetRetry()
            onConnected(true)
            tls.soTimeout = 48_000
        }

        override fun notice(payload: ByteArray) {
            val message = JSONObject(payload.decodeToString())
            runCatching { onNotice(message.getString("title"), message.getString("text")) }
        }

        override fun begin(metadata: ByteArray) {
            val file = JSONObject(metadata.decodeToString())
            val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.getString("extension"))
                ?: file.getString("defaultMime")
            history.begin(mime)
            if (Build.VERSION.SDK_INT >= 29) {
                openShared(file, mime)
            } else {
                val base = app.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: File(app.filesDir, "Downloads")
                val root = File(base, file.getString("folder"))
                if (!root.isDirectory && !root.mkdirs()) throw IOException()
                val staging = File.createTempFile(".inbound-", ".part", root)
                temp = staging
                stream = FileOutputStream(staging)
            }
        }

        @RequiresApi(29)
        private fun openShared(file: JSONObject, mime: String) {
            val metadata = ContentValues().apply {
                put(MediaStore.MediaColumns.DISPLAY_NAME, file.getString("name"))
                put(MediaStore.MediaColumns.MIME_TYPE, mime)
                put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS + "/" + file.getString("folder") + "/")
                put(MediaStore.MediaColumns.IS_PENDING, 1)
            }
            val resolver = app.contentResolver
            val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, metadata) ?: throw IOException()
            row = uri
            val descriptor = resolver.openFileDescriptor(uri, "w") ?: throw IOException()
            stream = android.os.ParcelFileDescriptor.AutoCloseOutputStream(descriptor)
        }

        override fun write(buffer: ByteArray, count: Int) {
            checkRunning()
            checkNotNull(stream).write(buffer, 0, count)
            history.wrote(count)
        }

        override fun sync() {
            checkNotNull(stream).use {
                it.flush()
                it.fd.sync()
            }
            stream = null
        }

        override fun publish(candidate: ByteArray): Boolean {
            val visible = candidate.decodeToString()
            if (Build.VERSION.SDK_INT >= 29) {
                val resolver = app.contentResolver
                val uri = checkNotNull(row)
                val key = MediaStore.MediaColumns.DISPLAY_NAME
                saved = resolver.query(uri, arrayOf(key), null, null, null)?.use {
                    if (it.moveToFirst()) it.getString(0) else null
                } ?: visible
                active()
                val publish = ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }
                if (resolver.update(uri, publish, null, null) != 1) throw IOException()
                row = null
                history.published(saved) { uri.toString() }
            } else {
                val staging = checkNotNull(temp)
                val root = checkNotNull(staging.parentFile)
                val destination = File(root, visible)
                if (destination.canonicalFile.parentFile != root.canonicalFile) throw IOException()
                try {
                    Files.move(staging.toPath(), destination.toPath())
                } catch (_: FileAlreadyExistsException) {
                    return false
                }
                temp = null
                saved = visible
                history.published(saved) {
                    FileProvider.getUriForFile(app, "${app.packageName}.fileprovider", destination).toString()
                }
            }
            return true
        }

        override fun received() { runCatching { onReceived(saved) } }

        override fun finish(abort: Boolean, disconnect: Boolean) {
            if (abort) {
                history.abort()
                runCatching { stream?.close() }
                row?.let { runCatching { app.contentResolver.delete(it, null, null) } }
                runCatching { temp?.delete() }
            }
            if (disconnect) onConnected(false)
        }
    }

    private fun installationId(): ByteArray = synchronized(idLock) {
        val file = AtomicFile(File(app.noBackupFilesDir, "lumadrop-id-v1"))
        if (file.baseFile.exists()) {
            val existing = file.readFully()
            if (existing.size == 32) return@synchronized existing
        }
        val id = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val stream = file.startWrite()
        try {
            stream.write(id)
            file.finishWrite(stream)
        } catch (e: Exception) {
            file.failWrite(stream)
            throw e
        }
        id
    }

    private companion object {
        const val PORT = 6780
        val idLock = Any()
    }
}
