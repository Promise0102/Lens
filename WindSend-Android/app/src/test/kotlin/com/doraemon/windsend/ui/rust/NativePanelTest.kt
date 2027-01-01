package com.doraemon.windsend.ui.rust

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs

class NativePanelTest {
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
