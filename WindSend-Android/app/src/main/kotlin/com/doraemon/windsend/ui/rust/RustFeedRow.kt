package com.doraemon.windsend.ui.rust

internal enum class FeedKind { History, Incoming, Outgoing }

/** Apply the native anchors to measured Android glyphs and media. Scale
 * factors are in half units of free space (start, centre, end). No second
 * layout round-trip is needed for a narrow, RTL or dynamically sized row. */
internal class FeedGeometry(
    kind: FeedKind, width: Int, scale: Int, rtl: Boolean,
    left: Int, private val lh: Int, right: Int, private val rh: Int, limit: Int, density: Float,
) {
    private val plan = intArrayOf(kind.ordinal, width, scale, rtl.bit(), left, lh, right, rh, limit, 0)
    init { RustUi.place(30, density, plan) }
    val maxWidth get() = plan[0]

    fun resolve(width: Int, height: Int): IntArray {
        val band = maxOf(plan[1], height)
        return intArrayOf(
            band + plan[2],
            plan[3], (band - lh) * plan[7] / 2,
            plan[4] - plan[5] * width, (band - height) * plan[7] / 2 + plan[8],
            plan[6], (band - rh) * plan[9] / 2 + plan[2],
        )
    }
}
