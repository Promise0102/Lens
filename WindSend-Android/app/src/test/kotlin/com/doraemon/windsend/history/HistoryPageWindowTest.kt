package com.doraemon.windsend.history

import com.doraemon.windsend.protocol.transfer.DownloadTargetBucket
import com.doraemon.windsend.ui.rust.HistoryCalendar
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class HistoryPageWindowTest {
    private fun entry(id: Int) = TransferHistoryEntry(
        id = id.toLong(), createdAtEpochMs = id.toLong(), direction = HistoryDirection.INCOMING,
        contentType = HistoryContentType.BATCH, peerDeviceId = "peer", peerDeviceName = "test",
        dataSizeBytes = 17L, isPinned = id % 2 == 1, diagnosticOpId = "op-$id",
    )

    @Test
    fun mixedRecordsKeepTheirSlotsAcrossMultipleNativePages() {
        val buffer = HistoryPageWindow()
        repeat(103) { id ->
            val files = when (id % 8) {
                0 -> null
                1 -> " "
                2 -> "<broken>"
                else -> """{"items":[{"name":"$id.jpg","sizeBytes":"$id"}]}"""
            }
            buffer.add(entry(id), files)
        }
        val page = buffer.finish(true)
        assertTrue(page.hasMore)
        assertEquals(103, page.items.size)
        page.items.forEachIndexed { id, row ->
            assertEquals(entry(id), row.copy(filesPayload = HistoryFilesPayload.EMPTY))
            if (id % 8 < 3) assertEquals(HistoryFilesPayload.EMPTY, row.filesPayload)
            else {
                assertEquals("$id.jpg", row.filesPayload.firstItem?.name)
                assertEquals(id.toLong(), row.filesPayload.totalBytes)
                assertTrue(row.filesPayload.imagesOnly)
            }
        }
    }

    @Test
    fun byteBoundariesAndMalformedMetadataNeverChangeOriginOrGrantAccess() {
        val buffer = HistoryPageWindow()
        val large = "ab".repeat(525_000)
        buffer.add(entry(1), """{"items":[{"name":"A","relativePath":"$large"}]}""")
        buffer.add(entry(2), """{"items":[{"name":"file","locationUri":"content://demo/12","standaloneDownloadBucket":"unknown","uriAccess":"bad"}]}""")
        val result = buffer.finish(false)
        assertFalse(result.hasMore)
        assertEquals(large.length, result.items[0].filesPayload.firstItem?.relativePath?.length)
        val second = result.items[1].filesPayload.firstItem!!
        assertEquals(HistoryFileOrigin.Unspecified, second.origin)
        assertEquals(HistoryUriAccess.UNAVAILABLE, second.uriAccess)
        assertFalse(second.hasUsableUri)
    }

    @Test
    fun calendarKeysAndRustCardPlansDoNotReadOrHashFileDetails() {
        val notLoaded = object : AbstractList<HistoryFileItem>() {
            override val size = 200
            override fun get(index: Int): HistoryFileItem = error("Unexpected item read")
            override fun hashCode(): Int = error("Unexpected list hash")
        }
        val payload = HistoryFilesPayload(notLoaded, 10L, 200, 0)
        val row = entry(1).copy(filesPayload = payload)
        for (pinned in listOf(true, false)) {
            val calendar = HistoryCalendar(listOf(row.copy(isPinned = pinned)))
            assertEquals("entry_1", calendar.key(0))
            assertEquals(5, calendar.card(0).filesShown)
            assertTrue(calendar.card(0).showAll)
        }
    }

    @Test
    fun allEntriesIncludingTheLastContributeToTheImageBadgeAndLazyDetails() {
        val items = List(HistoryFilesCodec.MAX_STORED_ITEMS) { index ->
            HistoryFileItem(
                name = "表情\u0000🦊 $index", relativePath = "目录/🦊 $index", sizeBytes = 1L shl 34,
                mimeType = "IMAGE/JPEG", locationUri = "content://demo/$index",
                uriAccess = HistoryUriAccess.PERSISTENT,
                origin = HistoryFileOrigin.StandaloneDownload(DownloadTargetBucket.entries.first()),
            )
        }
        val mixed = items.dropLast(1) + items.last().copy(mimeType = null)
        val buffer = HistoryPageWindow()
        for ((index, files) in listOf(items, mixed).withIndex()) {
            val payload = HistoryFilesPayload(files, totalBytes = Long.MAX_VALUE, totalFileCount = 240)
            buffer.add(entry(index), HistoryFilesCodec.encode(payload))
        }
        val page = buffer.finish(false)
        val a = page.items.first().filesPayload
        val b = page.items.last().filesPayload
        assertEquals(Long.MAX_VALUE, a.totalBytes)
        assertEquals(40, a.omittedItemCount)
        assertTrue(a.imagesOnly)
        assertFalse(b.imagesOnly)
        assertEquals(items.last(), a.items.last())
        assertTrue(a.items.last() === a.items.last())
        assertEquals(items.take(5), a.items.take(5))
        assertEquals(items, a.items)
        assertEquals(items.hashCode(), a.items.hashCode())
        assertEquals(mixed, b.items)
    }
}
