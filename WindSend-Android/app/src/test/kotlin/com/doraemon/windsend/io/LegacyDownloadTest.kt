package com.doraemon.windsend.io

import com.doraemon.windsend.protocol.io.ByteArrayByteSink
import com.doraemon.windsend.protocol.transfer.DownloadTargetBucket
import com.doraemon.windsend.protocol.transfer.OpenedDownloadTarget
import com.doraemon.windsend.protocol.transfer.SavedDownloadItem
import com.doraemon.windsend.runtime.RustRuntime
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.cancel
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.joinAll
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Test
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.file.Files

class LegacyDownloadTest {
    private fun fixture() = Files.createTempDirectory("lens-download-").toFile()

    @Test
    fun concurrentWritersKeepTheOriginalAndOnlyRemoveTheirOwnFiles() = runBlocking {
        val dir = fixture()
        val name = "新建文档.副本.pdf"
        val original = File(dir, name).apply { writeText("original") }
        val owners = List(24) { i ->
            async(Dispatchers.IO) {
                val owner = LegacyDownload.open(dir, name)
                owner.channel.write(ByteBuffer.wrap(byteArrayOf(i.toByte())))
                owner
            }
        }.awaitAll()
        check(owners.map { it.file }.toSet().size == owners.size)
        owners.mapIndexed { index, owner ->
            launch(Dispatchers.IO) {
                if (index % 2 == 0) owner.commit()
                owner.abort()
            }
        }.joinAll()
        check(original.readText() == "original")
        owners.forEachIndexed { index, owner ->
            if (index % 2 == 0) check(owner.file.readBytes().contentEquals(byteArrayOf(index.toByte())))
            else check(!owner.file.exists())
        }
    }

    @Test
    fun aReplacementIsNeverDeletedByStaleAbortOrFailedPublication() {
        val dir = fixture()
        val first = LegacyDownload.open(dir, ".nomedia")
        first.channel.close()
        val replacement = File(dir, "replacement").apply { writeText("survivor") }
        Files.move(replacement.toPath(), first.file.toPath(), java.nio.file.StandardCopyOption.REPLACE_EXISTING)
        check(runCatching { first.commit() }.exceptionOrNull() is IOException)
        first.abort()
        check(first.file.readText() == "survivor")

        val next = LegacyDownload.open(dir, ".nomedia")
        check(next.file.name == ".nomedia(1)")
        check(runCatching { next.commit { throw SecurityException("permission revoked") } }
            .exceptionOrNull() is SecurityException)
        next.abort()
        check(!next.file.exists() && first.file.readText() == "survivor")
        check(runCatching { LegacyDownload.open(dir, "../escape") }.exceptionOrNull() is IOException)
    }

    @Test
    fun cancellationAtTheWorkerHandoffAbortsOnlyPendingSinks() = runBlocking {
        val sinks = List(16) { ByteArrayByteSink(1) }
        sinks.mapIndexed { i, sink ->
            launch {
                val received = claimDownloadTarget(Dispatchers.IO) {
                    val descriptor = SavedDownloadItem("a", "a", 1, DownloadTargetBucket.FILES, "memory", "text/plain")
                    if (i % 2 == 0) currentCoroutineContext().cancel()
                    OpenedDownloadTarget(sink, descriptor)
                }
                received.sink.commit()
            }
        }.joinAll()
        sinks.forEachIndexed { i, sink ->
            check(sink.isAborted == (i % 2 == 0))
            check(sink.isCommitted == (i % 2 != 0))
        }
    }

    @Test
    fun customDirectoryPermissionFailureDoesNotSwitchStorageBackend() {
        for (modern in listOf(true, false)) {
            val selected = RustRuntime.storageTarget(true, "", "content://fixture/tree/图片", modern)
            check(selected == 1)
            check(RustRuntime.storageTarget(false, "content://fixture/tree/下载", "", modern) == 1)
            check(RustRuntime.storageTarget(true, "content://fixture/tree/下载", " ", modern) == if (modern) 2 else 3)
        }
    }
}
