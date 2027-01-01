package com.doraemon.windsend.ui.history

import com.doraemon.windsend.history.HistoryContentType
import com.doraemon.windsend.history.HistoryDirection
import com.doraemon.windsend.history.TransferHistoryEntry
import com.doraemon.windsend.ui.rust.EntryAction
import com.doraemon.windsend.ui.rust.HistoryCalendar
import com.doraemon.windsend.ui.rust.HistoryTree
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.home.ClipboardPullGesture
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

class HistoryWindowTest {
    @Test
    fun pagedCardsKeepCorrectPermissionsAcrossPinCollapseAndChunkEdges() {
        val items = List(67) { i ->
            TransferHistoryEntry(i.toLong(), 0, HistoryDirection.entries[i % 2],
                HistoryContentType.entries[i % 4], "peer", "desktop", 0, i % 9 == 0)
        }
        val calendar = HistoryCalendar(items)
        for (expanded in listOf(true, false)) {
            val tree = HistoryTree(calendar, false, false, expanded, false, false)
            var visited = 0
            for (i in 0 until tree.count) {
                val row = tree[i]
                if (row < 0) continue
                val entry = items[row]
                val card = calendar.card(row)
                assertSame(card, calendar.card(row))
                assertEquals(HistoryActionPolicy.supportsSystemShare(entry), EntryAction.Share in card.menu)
                assertEquals(HistoryActionPolicy.supportsOpenSavedFolder(entry), EntryAction.Folder in card.menu)
                assertEquals(entry.contentType == HistoryContentType.BATCH, card.disclosure)
                val menu = RustUi.page(67, intArrayOf(entry.contentType.dbValue, 0, 0, HistoryActionPolicy.flags(entry)))
                val commands = menu.drop(7).chunked(6)
                assertEquals(card.menu, commands.map { EntryAction.entries[it[0]] })
                assertEquals(14, commands[commands.lastIndex - 1][2])
                assertEquals(13, commands.last()[2])
                visited++
            }
            assertEquals(items.count { !it.isPinned || expanded }, visited)
        }
    }

    @Test
    fun restoringAndResettingTheViewportCannotRequestTheOldFooter() {
        val viewport = HistoryViewport(27, -32)
        viewport.last = 32
        assertEquals(1, RustUi.page(21, intArrayOf(34, viewport.last))[0])
        viewport.toStart()
        assertEquals(0, viewport.first)
        assertEquals(0, viewport.inset)
        assertEquals(-1, viewport.last)
        assertEquals(0, RustUi.page(21, intArrayOf(34, viewport.last))[0])
        assertEquals(1, viewport.reset)
    }

    @Test
    fun listRefreshRequiresAFreshPullAndExactlyOneUncancelledRelease() {
        var calls = 0
        val gesture = ClipboardPullGesture(96f, {}, { calls++ })
        gesture.down()
        gesture.dragNative(105f)
        gesture.cancel()
        gesture.releaseNative()
        assertEquals(0, calls)
        gesture.down()
        gesture.dragNative(5f)
        gesture.releaseNative()
        assertEquals(0, calls)
        gesture.rebound?.travelPx = 0f
        gesture.down()
        gesture.dragNative(110f)
        gesture.dragNative(-78f)
        gesture.releaseNative()
        assertEquals(0, calls)
        gesture.down()
        gesture.dragNative(110f)
        gesture.releaseNative()
        gesture.releaseNative()
        assertEquals(1, calls)
    }
}
