package com.doraemon.windsend.ui.rust

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FeedGeometryTest {
    @Test
    fun singleNativeMeasureKeepsActionsReadableAtDynamicTextSizesAndInRtl() {
        for (kind in FeedKind.entries) for (width in listOf(106, 180, 288, 412, 720)) {
            val left = if (kind == FeedKind.History) 60 else if (kind == FeedKind.Incoming) 28 else 0
            val right = if (kind == FeedKind.History) 102 else if (kind == FeedKind.Outgoing) 28 else 0
            val height = if (kind == FeedKind.History) 48 else right
            for (scale in listOf(900, 1250, 2000)) {
                fun scene(rtl: Boolean) = FeedGeometry(kind, width, scale, rtl, left, left, right, height, 296, 1f)
                val ltr = scene(false)
                val rtl = scene(true)
                assertTrue(ltr.maxWidth in 1..width)
                assertEquals(ltr.maxWidth, rtl.maxWidth)
                for (w in listOf(1, ltr.maxWidth / 2, ltr.maxWidth)) for (h in listOf(1, 32, 77, 138)) {
                    val row = ltr.resolve(w, h)
                    val mirror = rtl.resolve(w, h)
                    assertEquals(row[0], mirror[0])
                    val sizes = listOf(left to left, w to h, right to height)
                    for ((index, pair) in sizes.withIndex()) {
                        val (sx, sy) = pair
                        val x = row[1 + 2 * index]
                        val y = row[2 + 2 * index]
                        assertEquals(width - x - sx, mirror[1 + 2 * index])
                        assertEquals(y, mirror[2 + 2 * index])
                        assertTrue(x >= 0 && x + sx <= width && y >= 0 && y + sy <= row[0])
                        if (sx == 0) continue
                        for (j in index + 1..2) {
                            val (a, b) = sizes[j]
                            val u = row[1 + 2 * j]
                            val v = row[2 + 2 * j]
                            assertTrue(a == 0 || x + sx <= u || u + a <= x || y + sy <= v || v + b <= y)
                        }
                    }
                }
            }
        }
    }

    @Test
    fun identicalDrawingReusesOnlyTheMatchingControlGeometry() {
        val frame = ControlFrame()
        val colors = floatArrayOf(216f, 90f, 75f, 43f, 0f, 0f)
        fun changed(kind: Int = 23, fill: Int = 0, ink: Int = 1, edge: Int = 2) =
            frame.begin(kind, colors, fill, ink, edge)
        assertTrue(changed())
        frame.record(3, 0f, 0f, 216f, 43f, 0f, 1)
        repeat(100) { assertFalse(changed()) }
        for (i in colors.indices) {
            colors[i] += 1f
            assertTrue(changed())
            assertFalse(changed())
        }
        assertTrue(changed(kind = 23 or 256))
        assertTrue(changed(kind = 23 or 512))
        assertTrue(changed())
        assertTrue(changed(fill = 3))
        assertTrue(changed(fill = 3, ink = 4))
        assertTrue(changed(fill = 3, ink = 4, edge = 5))
        assertFalse(changed(fill = 3, ink = 4, edge = 5))
    }
}
