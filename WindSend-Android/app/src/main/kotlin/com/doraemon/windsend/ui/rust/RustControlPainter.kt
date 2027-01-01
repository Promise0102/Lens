package com.doraemon.windsend.ui.rust

import android.graphics.Canvas
import android.view.View

/** Reuse the command port and input array across native controls in a window. */
internal class RustControlPainter(private val dp: Float) {
    private val port = CanvasPort()
    private val samples = FloatArray(6)

    fun draw(canvas: Canvas, view: View, border: Int, kind: Int, fill: Int, tint: Int,
        value: Float = 0f, phase: Float = 0f, stroke: Float = 0f,
        width: Float = view.width / dp, height: Float = view.height / dp) {
        val checkpoint = canvas.save()
        try {
            canvas.scale(dp, dp)
            port.canvas = canvas
            samples[0] = width
            samples[1] = height
            samples[2] = value
            samples[3] = phase
            samples[4] = stroke
            samples[5] = if (view.isPressed) 1f else 0f
            val flags = kind or ((view.layoutDirection == View.LAYOUT_DIRECTION_RTL).bit() shl 8) or
                ((view.isFocused && view.isClickable).bit() shl 9)
            port.drawControl(flags, samples, fill, tint, border)
        } finally {
            port.canvas = null
            canvas.restoreToCount(checkpoint)
        }
    }
}
