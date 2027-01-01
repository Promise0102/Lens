package com.doraemon.windsend.io

import android.os.ParcelFileDescriptor
import com.doraemon.windsend.protocol.transfer.OpenedDownloadTarget
import com.doraemon.windsend.runtime.RustRuntime
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException
import java.nio.channels.FileChannel
import java.nio.file.StandardOpenOption

/** The worker owns a newly opened sink until the caller actually receives it. */
internal suspend fun claimDownloadTarget(
    dispatcher: CoroutineDispatcher,
    open: suspend () -> OpenedDownloadTarget,
): OpenedDownloadTarget {
    var pending: OpenedDownloadTarget? = null
    return try {
        withContext(dispatcher) { open().also { pending = it } }
    } catch (cancelled: CancellationException) {
        pending?.let { target ->
            withContext(NonCancellable + dispatcher) { runCatching { target.sink.abort() } }
        }
        throw cancelled
    }
}

/** CREATE_NEW keeps an existing file intact even when concurrent workers choose the same name. */
internal class LegacyDownload private constructor(
    val file: File,
    val channel: FileChannel,
    private val identity: ByteArray,
) {
    private var finished = false

    @Synchronized
    fun commit(publish: () -> Unit = {}) {
        check(!finished)
        channel.close()
        if (!RustRuntime.finishDownload(file.absolutePath, identity, remove = false)) {
            throw IOException("Download target changed before commit")
        }
        publish()
        finished = true
    }

    @Synchronized
    fun abort() {
        if (finished) return
        finished = true
        runCatching { channel.close() }
        discard(file, identity)
    }

    companion object {
        // Serialize only pathname mutations. Streaming, close and publication
        // do not hold this process-wide lock.
        private val lock = Any()

        private fun discard(file: File, identity: ByteArray) {
            synchronized(lock) {
                RustRuntime.finishDownload(file.absolutePath, identity, remove = true)
            }
        }

        fun preview(parent: File, name: String): File = candidate(parent, name) { file ->
            file.takeUnless { it.exists() }
        }

        fun open(parent: File, name: String): LegacyDownload = candidate(parent, name) { file ->
            val identity = ByteArray(24)
            val fd = synchronized(lock) { RustRuntime.createDownload(file.absolutePath, identity) }
            when (fd) {
                -1 -> return@candidate null
                -2 -> throw SecurityException("Cannot create download target")
                -3 -> throw IOException("Failed to create download target")
            }
            try {
                val channel = if (fd >= 0) {
                    val owner = ParcelFileDescriptor.adoptFd(fd)
                    try {
                        ParcelFileDescriptor.AutoCloseOutputStream(owner).channel
                    } catch (failure: Throwable) {
                        runCatching { owner.close() }
                        throw failure
                    }
                } else {
                    // Host JVM tests have no Android descriptor adapter.
                    check(fd == -4)
                    FileChannel.open(file.toPath(), StandardOpenOption.WRITE).also {
                        if (!RustRuntime.finishDownload(file.absolutePath, identity, remove = false)) {
                            it.close()
                            throw IOException("Download target changed while opening")
                        }
                    }
                }
                LegacyDownload(file, channel, identity)
            } catch (failure: Throwable) {
                discard(file, identity)
                throw failure
            }
        }

        private inline fun <T : Any> candidate(parent: File, name: String, attempt: (File) -> T?): T {
            val now = System.currentTimeMillis()
            var index = 0
            while (true) {
                val next = RustRuntime.storageName(1, name, index++, now)
                    ?: throw IOException("No safe download filename available")
                attempt(File(parent, next))?.let { return it }
            }
        }
    }
}
