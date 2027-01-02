package com.doraemon.windsend.ui.home

import com.doraemon.windsend.history.HistoryContentType
import com.doraemon.windsend.history.HistoryDirection
import com.doraemon.windsend.history.HistoryFileItem
import com.doraemon.windsend.history.HistoryFilesPayload
import com.doraemon.windsend.history.HistoryPageResult
import com.doraemon.windsend.history.HistoryRetentionPolicy
import com.doraemon.windsend.history.HistoryTabFilter
import com.doraemon.windsend.history.TransferHistoryEntry
import java.time.Instant
import java.time.ZoneOffset
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class LensRecentTest {
    private val now = Instant.parse("2026-04-02T10:30:00Z").toEpochMilli()
    private val day = 86_400_000L

    private fun file(id: Long, name: String = "file-$id", age: Long = 0L, pinned: Boolean = false) =
        TransferHistoryEntry(
            id = id, createdAtEpochMs = now - age, direction = HistoryDirection.INCOMING,
            contentType = HistoryContentType.FILE, peerDeviceId = "private-id", peerDeviceName = "Desktop",
            dataSizeBytes = 2048L, isPinned = pinned, diagnosticOpId = "op-$id",
            textPreview = "private preview", inlineText = "private text",
            filesPayload = HistoryFilesPayload(
                listOf(HistoryFileItem(name, relativePath = "private/path", locationUri = "content://private")),
            ),
        )

    private suspend fun recent(
        vararg records: TransferHistoryEntry,
        policy: HistoryRetentionPolicy = HistoryRetentionPolicy(),
    ) = loadLensRecent(policy, now, ZoneOffset.UTC, read = { query ->
        assertEquals(HistoryTabFilter.FILES, query.tab)
        if (query.offset == 0) assertEquals(2, query.limit)
        val rows = records.drop(query.offset).take(query.limit)
        HistoryPageResult(rows, query.offset + rows.size < records.size)
    }) { "Batch" }

    @Test
    fun emptyAndTextRecordsNeverProducePlaceholderRows() = runTest {
        assertTrue(recent().isEmpty())
        val text = file(1).copy(contentType = HistoryContentType.TEXT)
        val broken = file(2).copy(filesPayload = HistoryFilesPayload.EMPTY)
        assertTrue(recent(text, broken).isEmpty())
    }

    @Test
    fun oldPinnedRowsCannotDisplaceNewFilesAndTiesUseRowId() = runTest {
        val result = recent(
            file(1, age = 40 * day, pinned = true), file(2, age = day, pinned = true),
            file(5, "draft.PDF"), file(4, "backup.7Z"), file(3, age = 1),
        )
        assertEquals(listOf("op-5", "op-4"), result.map { it.opId })
        assertEquals(listOf("pdf", "archive"), result.map { it.kind })
    }

    @Test
    fun retentionPreservesPinsAndTreatsZeroAsUnlimited() = runTest {
        val old = file(1, age = 31 * day)
        val pin = old.copy(isPinned = true, id = 2, diagnosticOpId = "op-2")
        assertEquals(listOf("op-2"), recent(pin, old).map { it.opId })
        assertEquals(2, recent(pin, old, policy = HistoryRetentionPolicy(0, 0)).size)
        val limited = recent(file(4), file(3), policy = HistoryRetentionPolicy(0, 1))
        assertEquals(listOf("op-4"), limited.map { it.opId })
    }

    @Test
    fun summaryContainsOnlyBasenameDisplayNameSizeAndLocalTime() = runTest {
        val entry = file(7, "private\\path/demo.png\nprivate").copy(
            contentType = HistoryContentType.IMAGE, direction = HistoryDirection.OUTGOING, diagnosticOpId = null,
        )
        val result = recent(entry, file(6, age = day).copy(peerDeviceName = "private-id"))
        assertEquals(LensRecent("", "demo.png", "2.0 KB · Desktop", "10:30", false, "image"), result.first())
        assertEquals(LensRecent("op-6", "file-6", "2.0 KB", "4/1 10:30", true, "file"), result.last())
    }

    @Test
    fun batchUsesCountSummaryWithoutListingItsMembers() = runTest {
        val item = recent(file(1, "private").copy(contentType = HistoryContentType.BATCH)).single()
        assertEquals("Batch", item.name)
        assertEquals("folder", item.kind)
    }
}
