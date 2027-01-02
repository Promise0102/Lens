package com.doraemon.windsend.sync

import com.doraemon.windsend.history.HistoryDirection
import com.doraemon.windsend.history.HistoryFileItem
import com.doraemon.windsend.history.HistoryFileOrigin
import com.doraemon.windsend.history.HistoryUriAccess
import com.doraemon.windsend.history.IncomingRecord
import com.doraemon.windsend.history.TransferHistoryRecorder
import com.doraemon.windsend.protocol.transfer.DownloadTargetBucket
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LensIncomingHistoryTest {
    private data class Receipt(
        val direction: HistoryDirection,
        val deviceId: String,
        val name: String,
        val item: HistoryFileItem,
        val size: Long,
        val fileCount: Int,
        val directoryCount: Int,
        val operation: String?,
    )

    private val receipts = mutableListOf<Receipt>()
    private val recorder = object : TransferHistoryRecorder by TransferHistoryRecorder.NoOp {
        override fun recordFileTransferAsync(
            direction: HistoryDirection,
            peerDeviceId: String,
            peerDeviceName: String,
            items: List<HistoryFileItem>,
            totalBytes: Long,
            totalFileCount: Int,
            totalDirectoryCount: Int,
            diagnosticOpId: String?,
        ): IncomingRecord? {
            receipts += Receipt(
                direction, peerDeviceId, peerDeviceName, items.single(), totalBytes,
                totalFileCount, totalDirectoryCount, diagnosticOpId,
            )
            return null
        }
    }
    private var sequence = 0
    private val history = LensIncomingHistory("peer", "Desktop", { recorder }, { "id-" + ++sequence })

    @Test
    fun successfulCommitUsesFinalNameAndActualBytesExactlyOnce() {
        history.begin("application/pdf")
        history.wrote(65_536)
        history.wrote(9)
        assertTrue(receipts.isEmpty())
        history.published("draft (1).pdf") { "content://test/1" }
        history.published("duplicate.pdf") { "content://test/2" }
        val item = HistoryFileItem(
            name = "draft (1).pdf", sizeBytes = 65_545L, mimeType = "application/pdf",
            locationUri = "content://test/1", uriAccess = HistoryUriAccess.PERSISTENT,
            origin = HistoryFileOrigin.StandaloneDownload(DownloadTargetBucket.FILES),
        )
        assertEquals(Receipt(HistoryDirection.INCOMING, "peer", "Desktop", item, 65_545L, 1, 0, "id-1"), receipts.single())
        assertEquals(1, sequence)
    }

    @Test
    fun abortAndNonFileEventsNeverAccessHistory() {
        var lookups = 0
        history.published("no file") { lookups++; null }
        history.begin("image/png")
        history.wrote(32)
        history.abort()
        history.published("discarded.png") { lookups++; null }
        assertEquals(0, lookups)
        assertEquals(0, sequence)
        assertTrue(receipts.isEmpty())
    }

    @Test
    fun emptyAndLargeFilesHaveIndependentSizesAndOperationIds() {
        history.begin("application/octet-stream")
        history.published("empty") { null }
        history.begin("application/zip")
        repeat(65_536) { history.wrote(65_536) }
        history.published("archive.zip") { "content://test/3" }
        assertEquals(listOf(0L, 4_294_967_296L), receipts.map { it.size })
        assertEquals(listOf("id-1", "id-2"), receipts.map { it.operation })
    }

    @Test
    fun legacyProviderFailureAndRawPathsKeepOnlyMetadata() {
        history.begin("image/png")
        history.published("first.png") { throw IllegalArgumentException("no provider root") }
        history.begin("image/png")
        history.published("second.png") { "file:///private/second.png" }
        assertEquals(2, receipts.size)
        for (receipt in receipts) {
            assertNull(receipt.item.locationUri)
            assertEquals(HistoryUriAccess.UNAVAILABLE, receipt.item.uriAccess)
        }
    }

    @Test
    fun recorderFailureCannotInterruptACommittedTransferOrRetryIt() {
        var attempts = 0
        val failing = LensIncomingHistory("peer", "Desktop", { attempts++; error("storage failure") }, { "unused" })
        failing.begin("text/plain")
        failing.published("note.txt") { null }
        failing.published("note.txt") { null }
        assertEquals(1, attempts)
    }
}
