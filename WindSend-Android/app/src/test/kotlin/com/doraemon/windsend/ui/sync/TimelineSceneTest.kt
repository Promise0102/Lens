package com.doraemon.windsend.ui.sync

import com.doraemon.windsend.protocol.sync.ClipboardObservationSource
import com.doraemon.windsend.protocol.sync.ClipboardPayload
import com.doraemon.windsend.protocol.sync.TextBundle
import com.doraemon.windsend.sync.CatchUpReceipt
import com.doraemon.windsend.sync.ClipboardSyncTimelineItem
import com.doraemon.windsend.sync.ClipboardSyncUiPhase
import com.doraemon.windsend.sync.ClipboardSyncUiState
import com.doraemon.windsend.sync.SyncEventOrigin
import com.doraemon.windsend.sync.SyncStatusNoticeKind
import com.doraemon.windsend.ui.rust.RustUi
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TimelineSceneTest {
    private val state = ClipboardSyncUiState("device", "Desktop", "", sessionId = "new")
    private val local = SyncEventOrigin.Local("new", ClipboardObservationSource.FOREGROUND_CATCH_UP)
    private val text = ClipboardSyncTimelineItem.EventItem.fromPayload(
        "local", 0, 0x1_ffff_ffffL, local, ClipboardPayload.Text(TextBundle("hello")),
    )
    private val status = ClipboardSyncTimelineItem.StatusItem("notice", 0, SyncStatusNoticeKind.SESSION_OPENED)

    private fun scene(s: ClipboardSyncUiState) = TimelineScene(s, true, timelineMetadata(s.timeline, s.sessionId))

    @Test
    fun syncSurfaceClosesStaleCommandsAndKeepsAnExitWhenThePlanIsMissing() {
        fun panel(phase: ClipboardSyncUiPhase, current: Boolean = true, notify: Boolean = true) =
            SyncSurface.build(phase, current, true, true, notify, false, false, true)
        val live = panel(ClipboardSyncUiPhase.ACTIVE)
        assertTrue(live.edit && live.send && live.changeLink && live.diagnose)
        assertEquals(2, live.link)
        val covered = panel(ClipboardSyncUiPhase.ACTIVE, current = false)
        assertFalse(covered.toggle || covered.diagnose || covered.edit || covered.send || covered.changeLink)
        assertFalse(panel(ClipboardSyncUiPhase.PAUSED).edit)
        assertFalse(panel(ClipboardSyncUiPhase.CLOSING).toggle)
        assertTrue(panel(ClipboardSyncUiPhase.ACTIVE, notify = false).revoked)
        for (frame in listOf(null, intArrayOf(1), intArrayOf(0, 1, 2, 63))) {
            val fallback = SyncSurface.decode(frame, true, true, false)
            assertTrue(fallback.changeLink && fallback.revoked)
            assertFalse(fallback.send || fallback.edit)
        }
    }

    @Test
    fun notificationConsentIsOnlyValidForItsOriginalForegroundSession() {
        val consent = LinkConsent(state)
        assertTrue(consent.valid(state, true, false))
        assertFalse(consent.valid(state.copy(deviceId = "different"), true, false))
        assertFalse(consent.valid(state.copy(sessionId = "newer"), true, false))
        assertFalse(consent.valid(state.copy(phase = ClipboardSyncUiPhase.CLOSING), true, false))
        assertFalse(consent.valid(state.copy(phase = ClipboardSyncUiPhase.PAUSED), true, false))
        assertFalse(consent.valid(state, false, false))
        assertFalse(consent.valid(state, true, true))
    }

    @Test
    fun editStatesPreserveTheCursorAndNeverEnableAnEmptyOrDuplicateSend() {
        val plan = ComposerPlan(256, 1600)
        assertEquals(48, plan.frame[3])
        assertEquals(listOf(1, 4), plan.frame.slice(9..10))
        for (running in listOf(false, true)) for (sending in listOf(false, true)) {
            for (draft in listOf(false, true)) {
                val commands = plan.commands(running, sending, draft)
                assertEquals(running, commands and 1 != 0)
                assertEquals(running && !sending && draft, commands and 2 != 0)
            }
        }
        val length = "e\u0301\uD83D\uDC31".length
        assertEquals(0, selectionOffset(0, length))
        assertEquals(length, selectionOffset(-1, length))
        assertEquals(length, selectionOffset(length, length))
        assertEquals(2, selectionOffset(2, length))
        assertEquals(0, selectionOffset(length, 0))
    }

    @Test
    fun delayedSuccessfulSendCannotEraseSubsequentEditsOrClearAnotherSession() {
        val request = DraftRequest(state, 4)
        assertTrue(request.canClear(state.copy(outboundAckUpTo = 12), true, 4))
        assertFalse(request.canClear(state, true, 5))
        assertFalse(request.canClear(state, false, 4))
        assertFalse(request.canClear(state.copy(sessionId = "reconnected"), true, 4))
        assertFalse(request.canClear(state.copy(deviceId = "other"), true, 4))
    }

    @Test
    fun nativeTranscriptPutsTheNewestReceiptLastAndDoesNotMoveSomeoneReadingOlderItems() {
        val early = text.copy(id = "early")
        val page = scene(state.copy(timeline = listOf(early, status, text)))
        val position = SyncViewport()
        val loaded = page.transcript(position, first = true, arrived = true)
        assertEquals(listOf(1, 2, -1, 2, 1, 0), loaded.toList())
        assertEquals(listOf(0, 1, 2), loaded.drop(3).map { page.rows[it].index })
        position.distance = 2
        assertEquals(0, page.transcript(position, first = false, arrived = true)[1])
        assertEquals(1, page.transcript(position, first = true, arrived = false)[1])
        position.distance = 1
        assertEquals(3, page.transcript(position, first = false, arrived = true)[1])
        assertEquals(0, page.transcript(position, first = false, arrived = false)[1])
        val idle = state.copy(timeline = listOf(status))
        assertEquals(listOf(0, 0, -1, 0, -2), scene(idle).transcript(position, false, true).toList())
        assertEquals(listOf(0, 0, -1), scene(idle.copy(phase = ClipboardSyncUiPhase.PAUSED))
            .transcript(position, false, true).toList())
        position.idle = true
        assertEquals(2, page.transcript(position, false, true)[1])
    }

    @Test
    fun pendingMenuCannotTargetReplacementRowsAnotherDeviceOrAnInactiveSession() {
        val visible = state.copy(timeline = listOf(status, text))
        val target = SyncTarget(visible, text)
        assertTrue(target.available(visible.copy(outboundAckUpTo = 5), true))
        assertFalse(target.available(visible, false))
        assertFalse(target.available(visible.copy(sessionId = "reset"), true))
        assertFalse(target.available(visible.copy(deviceId = "second"), true))
        assertFalse(target.available(visible.copy(timeline = listOf(status)), true))
        assertFalse(target.available(visible.copy(timeline = listOf(text.copy())), true))
        val expired = text.copy(payload = null, isImage = true, imageEvictedFromMemory = true)
        assertFalse(target.available(visible.copy(timeline = listOf(expired)), true))
        val commands = scene(visible.copy(timeline = listOf(expired))).rows.single().bubble!!.actions
        val dialog = RustUi.page(69, commands)
        assertEquals(listOf(-1, 2), dialog.drop(7).chunked(6).map { it.first() })
        assertEquals(13, dialog[15])
    }

    @Test
    fun reverseOrderDoesNotMixReceiptsAcrossSessionRestarts() {
        val old = text.copy(id = "old", origin = local.copy(sessionId = "old"))
        val s = state.copy(timeline = listOf(old, status, text), outboundAckUpTo = 0x1_ffff_fffeL)
        val view = scene(s)
        assertEquals(listOf(2, 1, 0), view.rows.map { it.index })
        assertEquals(CatchUpReceipt.PENDING, view.rows.first().bubble?.receipt)
        assertEquals(null, view.rows[1].bubble)
        assertEquals(null, view.rows[2].bubble?.receipt)
        val confirmed = scene(s.copy(outboundAckUpTo = 0x2_0000_0000L))
        assertEquals(CatchUpReceipt.CONFIRMED, confirmed.rows.first().bubble?.receipt)
        assertEquals(null, confirmed.rows.last().bubble?.receipt)
        val paused = scene(s.copy(phase = ClipboardSyncUiPhase.PAUSED))
        assertEquals(CatchUpReceipt.UNCONFIRMED, paused.rows.first().bubble?.receipt)
    }

    @Test
    fun idleSessionsNeverExposeEventsInTheStatusList() {
        val idle = state.copy(timeline = listOf(status, status.copy(id = "again")))
        assertEquals(listOf(0, 1), scene(idle).rows.map { it.index })
        assertTrue(scene(idle.copy(phase = ClipboardSyncUiPhase.PAUSED)).rows.isEmpty())
        val active = scene(idle.copy(timeline = idle.timeline + text))
        assertEquals(0, active.header[0])
        assertEquals(listOf(2,1,0), active.rows.map { it.index })
    }

    @Test
    fun evictedPngCannotPreviewCopyOrSaveAndLongTextRetainsDisclosure() {
        val image = text.copy(id = "image", previewPlainText = null, isImage = true, payload = ClipboardPayload.ImagePng(byteArrayOf(1)))
        val evicted = image.copy(id = "discarded", payload = null, imageEvictedFromMemory = true)
        val long = text.copy(previewPlainText = "a".repeat(301))
        val rows = scene(state.copy(timeline = listOf(long, image, evicted))).rows
        assertEquals(listOf(2), rows[0].bubble?.actions?.toList())
        assertEquals(0, rows[0].bubble?.layout?.get(0))
        assertEquals(listOf(0,1,2), rows[1].bubble?.actions?.toList())
        assertEquals(1, rows[1].bubble?.layout?.get(0))
        assertEquals(2, rows[2].bubble?.layout?.get(0))
        assertEquals(Int.MAX_VALUE, rows[2].bubble?.expandedLines)
        assertFalse(timelineMetadata(listOf(text), "new").isEmpty())
    }
}
