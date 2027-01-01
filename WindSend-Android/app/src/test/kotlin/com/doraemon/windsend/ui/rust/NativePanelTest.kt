package com.doraemon.windsend.ui.rust

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs

class NativePanelTest {
    @Test
    fun homeFrameKeepsFeedbackAboveTheActionAndExternalPaddingOutOfItsHitBox() {
        for (width in listOf(220, 360, 940)) for (height in listOf(144, 420, 900)) {
            val ltr = RustUi.page(80, intArrayOf(width, height, 1000, 0, 260, 58, 220, 270))
            val rtl = RustUi.page(80, intArrayOf(width, height, 1000, 1, 260, 58, 220, 270))
            assertEquals(height, ltr[0] + ltr[1])
            assertEquals(width, ltr[3] + rtl[3] + ltr[2])
            assertTrue(ltr[6] >= ltr[0])
            assertTrue(ltr[6] + ltr[7] <= ltr[4])
            assertEquals(ltr.drop(4), rtl.drop(4))
        }
    }

    @Test
    fun preferenceLayoutKeepsTheTrackAndRestoresTheValueAfterCancelledDrag() {
        assertEquals(listOf(600, 16, 8, 4, 48, 16, 12), RustUi.page(79, intArrayOf(420, 1000, 16, 8)).toList())
        assertEquals(listOf(600, 6, 8, 4, 48, 8, 12), RustUi.page(79, intArrayOf(240, 1800, 16, 8)).toList())
        for (rtl in 0..1) {
            fun track(kind: Int, pending: Int, x: Float): List<Int> {
                val state = intArrayOf(1, 8, 3, pending, kind, 240, 1000, rtl)
                RustUi.place(17, x, state)
                return state.take(2)
            }
            val right = if (rtl == 1) 1 else 8
            assertEquals(listOf(right, 0), track(1, 3, 240f))
            assertEquals(listOf(3, 0), track(4, right, 0f))
            assertEquals(listOf(right, 1), track(2, 3, 240f))
            assertEquals(listOf(6, 1), track(5, 3, 6f))
            assertEquals(listOf(if (rtl == 1) 2 else 4, 1), track(7, 3, 0f))
        }
    }

    @Test
    fun historyControlsScrollWithoutTakingTheWholeScreenOrShrinkingHitTargets() {
        val regular = RustUi.page(78, intArrayOf(400, 1000))
        val small = RustUi.page(78, intArrayOf(245, 2000))
        assertEquals(listOf(48, 8, 16, 252, 220, 60), regular.toList())
        assertEquals(listOf(48, 4, 16, 400, 336, 60), small.toList())
        for (edit in 0..1) for (text in 0..1) {
            val search = intArrayOf(edit, text, 0)
            RustUi.place(22, 0f, search)
            assertEquals(listOf(edit, edit * text, 1 - edit), search.toList())
        }
    }

    @Test
    fun relayAndPairingEditorsKeepTargetsAndSubmitAfterValidation() {
        val large = RustUi.page(77, intArrayOf(2_000))
        assertEquals(listOf(52, 8, 13, 16, 48, 8, 144, 3, 5), large.toList())
        for (mode in 0..2) for (error in 0..1) {
            val count = RustUi.page(24, intArrayOf(mode, 0, 1, 1, 0, error)).size - 1
            val prompt = RustUi.page(76, intArrayOf(220, 200, 1800, 0, 1, 0, count, 2, 0, 1))
            assertEquals(listOf(-1) + (0 until count) + (-2), prompt.drop(3))
        }
        assertEquals(listOf(1, 1, 0, 0, 1, 2, 3, 4),
            RustUi.page(23, intArrayOf(220, 1800, 1, 1, 1, 1)).toList())
    }

    @Test
    fun promptRowsKeepAllCommandsAndWrapTheEntireAccessibleDescription() {
        val rows = RustUi.page(76, intArrayOf(260, 220, 1800, 420, 1, 1, 10, 2, 0))
        assertEquals(listOf(420, 12, 8, -1, -2) + (0..9), rows.toList())
        val caption = RustUi.page(76, intArrayOf(360, 600, 1000, 0, 0, 1, 0, 1, 0))
        assertEquals(listOf(-1, -2), caption.drop(3))
        for (rtl in listOf(false, true)) {
            layout("""{"kind":"prompt","title":"1","detail":"1","actions":[],"shaped":true,"rtl":$rtl}""",
                180, 2f, 0, -1)
        }
    }

    @Test
    fun detailSheetDoesNotSelectLoadingPrefixesOrExpandHugeFileLists() {
        fun plan(kind: Int, content: Int, count: Int, files: Int = 0) =
            RustUi.page(75, intArrayOf(kind, content, 1, count, 90, files, 4, 1, 0, 1500)).toList()
        assertEquals(listOf(0, 0, 0, 180, 0, 1), plan(0, 0, 2))
        assertEquals(listOf(1, 1, 0, 180), plan(0, 1, 1))
        assertEquals(listOf(1, 7, 1, 180, 2), plan(0, 2, 7))
        assertEquals(listOf(2, 0, 0, 180, 3), plan(0, 3, 0))
        assertEquals(listOf(3, 0, 0, 180, 4, 6), plan(2, 0, 0, 1))
        assertEquals(listOf(4, 100_000, 1, 180, 8), plan(3, 0, 0, 100_000))
        for (rtl in listOf(false, true)) {
            layout("""{"kind":"row","title":"1","detail":"1","leading":true,"actions":[],"shaped":true,"rtl":$rtl}""",
                160, 2f, 0, -1)
        }
    }

    private fun layout(body: String, width: Int, scale: Float, count: Int, blocked: Int, fields: Int = 0): FloatArray {
        val handle = RustUi.panel(0L, body.toByteArray(), 0L)
        assertTrue(handle != 0L)
        try {
            val base = 7 + 3 * (4 + count + fields)
            val frame = FloatArray(base + count * 4)
            frame[0] = width.toFloat()
            frame[2] = scale
            frame[3] = 8f
            assertTrue(RustUi.frame(handle, 0x200, 0, frame, null) > 0)
            for (i in 0 until 4 + count + fields) {
                val p = 7 + i * 3
                val available = frame[p]
                assertTrue(available in 0f..width.toFloat())
                if (i >= 4 + count) assertTrue(available >= 48f)
                // Simulate measured platform lines, including wrapped headings.
                frame[p] = if (available > 0) frame[p + 1] * scale * if (i == 0) 4f else 2f else 0f
            }
            val height = RustUi.frame(handle, 0x400, 0, frame, null)
            assertTrue(height > 0)
            frame[1] = height.toFloat()
            assertEquals(height, RustUi.frame(handle, 0, 0, frame, null))
            for (i in 0 until count) {
                val p = base + i * 4
                val x = frame[p]
                val y = frame[p + 1]
                val w = frame[p + 2]
                val h = frame[p + 3]
                assertTrue(x >= -0.01f && y >= 0f && w >= 48f && h >= 48f)
                assertTrue(x + w <= width + 0.01f && y + h <= height)
                frame[5] = x + w / 2
                frame[6] = y + h / 2
                assertEquals(if (i == blocked) 0 else i + 1, RustUi.frame(handle, 1, 0, frame, null))
                RustUi.frame(handle, 5, 0, frame, null)
            }
            return frame.copyOfRange(base, frame.size)
        } finally {
            RustUi.panel(handle, null, 0L)
        }
    }

    @Test
    fun largeTextAndMirroredTouchUseTheSameBoundsAsKeyboardTargets() {
        val card = """{"shaped":true,"kind":"device","open":true,"title":"1","detail":"1","status":"1",
            "hint":"1","actions":[["open","",true],["text","",true],["more","",true],["retry","1",true],
            ["connect","1",true],["copy","1",true],["push","1",false],["files","1",true]]}"""
        for (width in listOf(144, 218, 265, 375, 600)) for (scale in listOf(.9f, 1f, 1.5f, 2f)) {
            val normal = layout(card, width, scale, 8, 6)
            val rtl = layout(card.replace("{", "{\"rtl\":true,"), width, scale, 8, 6)
            for (i in normal.indices step 4) {
                assertTrue(abs(normal[i] + normal[i+2] + rtl[i] - width) < 0.01f)
                for (n in 1..3) assertEquals(normal[i+n], rtl[i+n], .01f)
            }
        }
    }

    @Test
    fun menusKeepDisabledActionsAndProgressCanAlwaysBeCancelled() {
        val menu = """{"shaped":true,"kind":"commands","title":"1","detail":"1",
            "actions":[["files","1",false],["edit","1",true],["delete","1",true]]}"""
        val transfer = """{"shaped":true,"kind":"progress","title":"1","detail":"1",
            "hint":"1","progress":0.3,"actions":[["cancel","1",true]]}"""
        for (width in listOf(155, 300, 528)) {
            layout(menu, width, 2f, 3, 0)
            layout(transfer, width, 2f, 1, -1)
        }
    }

    @Test
    fun settingsHeaderAndWrappedCommandsKeepDistinctEnabledTargets() {
        fun check(kind: String, roles: List<String>, disabled: Int = -1, fields: Int = 0) {
            val actions = roles.mapIndexed { index, name -> """["$name","1",${index != disabled}]""" }.joinToString(",")
            val labels = List(fields) { "\"1\"" }.joinToString(",")
            val data = """{"kind":"$kind","shaped":true,"title":"1","detail":"1","leading":true,
                "enabled":true,"fields":[$labels],"actions":[$actions]}"""
            for (width in listOf(144, 196, 320, 680)) for (scale in listOf(1f, 2f)) {
                val normal = layout(data, width, scale, roles.size, disabled, fields)
                val rtl = layout(data.replace("{", "{\"rtl\":true,"), width, scale, roles.size, disabled, fields)
                for (i in normal.indices step 4) {
                    assertTrue(abs(normal[i] + normal[i+2] + rtl[i] - width) < .01f)
                    for (j in 1..3) assertEquals(normal[i+j], rtl[i+j], .01f)
                }
            }
        }
        check("header", listOf("theme", "colors", "history", "settings", "more"))
        check("home_menu", listOf("system", "seed1", "seed2"), 1)
        check("empty", listOf("add", "restore"))
        check("home_error", listOf("retry", "restore", "diagnostics"))
        check("row", listOf("main", "reset"))
        check("toggle", listOf("info", "main"), 1)
        check("check", listOf("main"))
        check("summary", listOf("confirm"))
        check("actions", listOf("plain", "plain", "filled"), 1)
        check("segments", listOf("0", "1", "2"), 2)
        check("connection", listOf("edit", "screen", "ping", "key", "cert"), -1, 5)
        check("notice", listOf("content_copy", "open_in_new", "share", "bug_report", "warning", "close"))
        check("title_notice", listOf("content_copy", "open_in_new", "share", "bug_report", "history", "close"))
        check("result_copy", listOf("history", "content_copy"), 1)
        check("result_failure", listOf("bug_report"))
        check("toolbar", listOf("back", "play", "refresh", "delete", "share"), 1)
        check("draft_head", listOf("back", "bug_report", "cleaning_services", "content_paste", "send"), 4)
        check("draft_send", listOf("content_paste", "send"), 1)
        check("options", listOf("play", "delete", "content_copy", "share", "description"), 2)
        check("log_event", listOf("open", "session", "operation", "copy"))
        check("log_stats", listOf("live"))
        check("log_strip", listOf("copy", "export"))
    }

    @Test
    fun probingCollapsedLabelsNeitherSchedulesFramesNorCreatesInvisibleTargets() {
        val card = """{"kind":"device","shaped":true,"open":false,
            "actions":[["open","",true],["copy","1",true]]}"""
        val handle = RustUi.panel(0L, card.toByteArray(), 0L)
        assertTrue(handle != 0L)
        try {
            val frame = FloatArray(33)
            frame[0] = 144f
            frame[2] = .9f
            frame[4] = 1f
            val expanded = RustUi.frame(handle, 0x200, 0L, frame, null)
            assertTrue(expanded > 0)
            assertTrue(frame[22] > 0f)
            frame[22] = 60f
            val collapsed = RustUi.frame(handle, 0x400, 0L, frame, null)
            assertTrue(collapsed in 1 until expanded)
            assertTrue(frame.slice(29..32).all { it == 0f })
            assertEquals(collapsed, RustUi.frame(handle, 0, 0L, frame, null))
            RustUi.panel(handle, card.replace("false", "true").toByteArray(), 10L)
            assertTrue(RustUi.frame(handle, 0x200, 10L, frame, null) > 0)
            frame[22] = 60f
            assertEquals(-collapsed, RustUi.frame(handle, 0x400, 10L, frame, null))
            assertTrue(frame.slice(29..32).all { it == 0f })
            assertTrue(RustUi.frame(handle, 0x400, 220L, frame, null) > collapsed)
            assertTrue(frame[31] >= 48f && frame[32] >= 60f)
        } finally {
            RustUi.panel(handle, null, 0L)
        }
    }

    @Test
    fun mismatchedOrInvalidMeasurementsDoNotBecomeTargets() {
        val panel = """{"kind":"commands","shaped":true,"actions":[["files","1",true]]}"""
        val handle = RustUi.panel(0L, panel.toByteArray(), 0L)
        try {
            assertEquals(0, RustUi.frame(handle, 0x200, 0L, FloatArray(19), null))
            val slots = FloatArray(26)
            slots[7] = Float.NaN
            assertEquals(0, RustUi.frame(handle, 0x400, 0L, slots, null))
        } finally {
            RustUi.panel(handle, null, 0L)
        }
    }
}
