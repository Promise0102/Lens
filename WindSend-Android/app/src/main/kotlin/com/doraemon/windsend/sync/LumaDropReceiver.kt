package com.doraemon.windsend.sync

import android.content.ContentValues
import android.content.Context
import android.os.Build
import android.os.Environment
import android.os.SystemClock
import android.provider.MediaStore
import android.util.AtomicFile
import android.webkit.MimeTypeMap
import androidx.annotation.RequiresApi
import com.doraemon.windsend.protocol.device.DeviceProfile
import java.io.*
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.Socket
import java.nio.ByteBuffer
import java.nio.file.FileAlreadyExistsException
import java.nio.file.Files
import java.security.KeyStore
import java.security.SecureRandom
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.util.Locale
import java.util.concurrent.atomic.AtomicReference
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.TrustManagerFactory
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
    private val onNotice: (String, String, String, String, List<String>) -> Unit,
) {
    private val app = context.applicationContext
    private val stopped = CompletableDeferred<Unit>()
    private val active = AtomicReference<Socket?>(null)
    private val install by lazy { installationId() }

    fun close() {
        stopped.complete(Unit)
        runCatching { active.getAndSet(null)?.close() }
    }

    suspend fun run() {
        var backoff = 1_000L
        try {
            while (!stopped.isCompleted) {
                currentCoroutineContext().ensureActive()
                var connectedAt = 0L
                try {
                    val peer = profile()
                    val addr = peer?.takeUnless { it.onlyUseRelay }?.let { privateAddress(it.ip) }
                    if (peer != null && addr != null) {
                        val raw = Socket(Proxy.NO_PROXY)
                        active.set(raw)
                        raw.use {
                            checkActive(peer)
                            raw.connect(InetSocketAddress(addr, PORT), 5_000)
                            raw.soTimeout = 10_000
                            verifiedTls(raw, peer).use { tls ->
                                val input = DataInputStream(tls.inputStream.buffered(32 * 1024))
                                val output = DataOutputStream(tls.outputStream)
                                checkActive(peer)
                                authenticate(input, output, peer)
                                checkActive(peer)
                                connectedAt = SystemClock.elapsedRealtime()
                                onConnected(true)
                                tls.soTimeout = 48_000
                                receive(peer, input, output)
                            }
                        }
                    }
                } catch (cancel: CancellationException) {
                    throw cancel
                } catch (_: Exception) {
                    // Fail closed. Never log secrets, server details or file names.
                } finally {
                    runCatching { active.getAndSet(null)?.close() }
                    if (connectedAt != 0L) {
                        onConnected(false)
                        if (SystemClock.elapsedRealtime() - connectedAt >= 15_000L) backoff = 1_000L
                    }
                }
                if (stopped.isCompleted) break
                withTimeoutOrNull(backoff + Random.nextLong(backoff / 5 + 1)) { stopped.await() }
                backoff = minOf(60_000L, backoff * 2)
            }
        } finally {
            close()
        }
    }

    private suspend fun checkActive(peer: DeviceProfile) {
        currentCoroutineContext().ensureActive()
        if (stopped.isCompleted) throw IOException()
        val now = profile() ?: throw IOException()
        if (now.id != peer.id || now.ip != peer.ip || now.onlyUseRelay ||
            now.secretKeyHex != peer.secretKeyHex || now.trustedCertificatePem != peer.trustedCertificatePem
        ) throw IOException()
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

    private fun authenticate(input: DataInputStream, output: DataOutputStream, peer: DeviceProfile) {
        val challenge = ByteArray(32).also(input::readFully)
        val key = peer.secretKeyHex
        require(key.length == 64 && key.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' })
        val raw = ByteArray(32) { key.substring(it * 2, it * 2 + 2).toInt(16).toByte() }
        val mac = Mac.getInstance("HmacSHA256")
        try {
            mac.init(SecretKeySpec(raw, "HmacSHA256"))
        } finally {
            raw.fill(0)
        }
        val name = phoneName().toByteArray(Charsets.UTF_8)
        val size = byteArrayOf((name.size ushr 8).toByte(), name.size.toByte())
        mac.update("LumaDrop/1".toByteArray(Charsets.US_ASCII))
        mac.update(challenge)
        mac.update(install)
        mac.update(size)
        mac.update(name)
        output.write(install)
        output.write(size)
        output.write(name)
        output.write(mac.doFinal())
        output.flush()
        if (input.readUnsignedByte() != 1) throw IOException()
    }

    private suspend fun receive(peer: DeviceProfile, input: DataInputStream, output: DataOutputStream) {
        while (true) {
            val type = input.readUnsignedByte()
            checkActive(peer)
            when (type) {
                0 -> Unit
                1 -> {
                    val name = readText(input, 1024)
                    require(name.isNotBlank() && name != "." && name != ".." && name == name.trim())
                    require(!name.endsWith('.') && name.none { badChar(it) || it in "/\\:*?\"<>|" })
                    val length = input.readLong()
                    require(length in 0L..(4L * 1024 * 1024 * 1024))
                    checkActive(peer)
                    val saved = if (Build.VERSION.SDK_INT >= 29) {
                        saveShared(name, length, input, peer)
                    } else {
                        savePrivate(name, length, input, peer)
                    }
                    output.writeByte(1)
                    output.flush()
                    runCatching { onReceived(saved) }
                    continue
                }
                2 -> {
                    val notice = JSONObject(readText(input, 8192))
                    val kind = notice.get("kind") as String
                    val source = notice.get("app") as String
                    require(kind in setOf("progress", "done", "choice"))
                    require(source.isNotBlank() && source.toByteArray().size <= 64 && source.none(::badChar))
                    fun clean(s: String): String = s.filterNot(::badChar)
                    val title = clean((notice.opt("title") as? String).orEmpty())
                    val question = clean((notice.opt("question") as? String).orEmpty())
                    val items = notice.optJSONArray("options")
                    val options = if (items == null) emptyList() else {
                        require(items.length() <= 64)
                        List(items.length()) { clean(items.get(it) as String) }
                    }
                    checkActive(peer)
                    runCatching { onNotice(kind, source, title, question, options) }
                }
                else -> throw IOException()
            }
            output.writeByte(type)
            output.flush()
        }
    }

    private suspend fun copy(input: DataInputStream, output: FileOutputStream, length: Long, peer: DeviceProfile) {
        var remaining = length
        val buffer = ByteArray(64 * 1024)
        while (remaining > 0L) {
            if (stopped.isCompleted) throw IOException()
            currentCoroutineContext().ensureActive()
            val count = input.read(buffer, 0, minOf(buffer.size.toLong(), remaining).toInt())
            if (count <= 0) throw EOFException()
            output.write(buffer, 0, count)
            remaining -= count
        }
        output.flush()
        output.fd.sync()
        checkActive(peer)
    }

    @RequiresApi(29)
    private suspend fun saveShared(name: String, length: Long, input: DataInputStream, peer: DeviceProfile): String {
        val resolver = app.contentResolver
        val extension = name.substringAfterLast('.', "").lowercase(Locale.ROOT)
        val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension) ?: "application/octet-stream"
        val metadata = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, name)
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(MediaStore.MediaColumns.RELATIVE_PATH, Environment.DIRECTORY_DOWNLOADS + "/棱光互联/")
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, metadata) ?: throw IOException()
        var published = false
        try {
            val descriptor = resolver.openFileDescriptor(uri, "w") ?: throw IOException()
            android.os.ParcelFileDescriptor.AutoCloseOutputStream(descriptor).use {
                copy(input, it, length, peer)
            }
            val key = MediaStore.MediaColumns.DISPLAY_NAME
            val result = resolver.query(uri, arrayOf(key), null, null, null)?.use {
                if (it.moveToFirst()) it.getString(0) else null
            } ?: name
            checkActive(peer)
            val publish = ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }
            if (resolver.update(uri, publish, null, null) != 1) throw IOException()
            published = true
            return result
        } finally {
            if (!published) runCatching { resolver.delete(uri, null, null) }
        }
    }

    private suspend fun savePrivate(name: String, length: Long, input: DataInputStream, peer: DeviceProfile): String {
        val base = app.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: File(app.filesDir, "Downloads")
        val root = File(base, "棱光互联")
        if (!root.isDirectory && !root.mkdirs()) throw IOException()
        val tmp = File.createTempFile(".inbound-", ".part", root)
        try {
            FileOutputStream(tmp).use { copy(input, it, length, peer) }
            val ext = name.lastIndexOf('.').takeIf { it > 0 } ?: name.length
            for (index in 0..9999) {
                checkActive(peer)
                val visible = if (index == 0) name else name.take(ext) + " (" + index + ")" + name.substring(ext)
                val destination = File(root, visible)
                if (destination.canonicalFile.parentFile != root.canonicalFile) throw IOException()
                try {
                    Files.move(tmp.toPath(), destination.toPath())
                    return visible
                } catch (_: FileAlreadyExistsException) {
                    // Never replace an earlier transfer.
                }
            }
            throw IOException()
        } finally {
            tmp.delete()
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
        fun badChar(c: Char): Boolean =
            c.isISOControl() || c in '\u2028'..'\u202e' || c in '\u2066'..'\u2069'

        fun readText(input: DataInputStream, limit: Int): String {
            val size = input.readUnsignedShort()
            require(size in 1..limit)
            val body = ByteArray(size).also(input::readFully)
            return Charsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(body)).toString()
        }

        fun privateAddress(value: String): InetAddress? {
            val parts = value.trim().split('.')
            if (parts.size != 4) return null
            val octets = IntArray(4)
            for (index in 0..3) {
                val n = parts[index].toIntOrNull() ?: return null
                if (n !in 0..255 || n.toString() != parts[index]) return null
                octets[index] = n
            }
            val a = octets[0]
            val b = octets[1]
            if (!(a == 10 || a == 172 && b in 16..31 || a == 192 && b == 168 || a == 100 && b in 64..127)) return null
            return InetAddress.getByAddress(ByteArray(4) { octets[it].toByte() })
        }

        fun phoneName(): String {
            val model = Build.MODEL.orEmpty().trim()
            return when (model.uppercase(Locale.ROOT)) {
                "PGU110", "OPPO PGU110" -> "OPPO Find N2"
                "23127PN0CC", "23127PN0CG", "23127PN0GC", "23127PN0G", "23127PN0CC/G", "XIAOMI 14" -> "小米 14"
                else -> model.filterNot(::badChar).trim().takeIf { it.isNotBlank() && it.toByteArray().size <= 120 }
                    ?: "Android"
            }
        }
    }
}
