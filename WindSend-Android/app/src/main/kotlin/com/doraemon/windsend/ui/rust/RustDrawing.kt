package com.doraemon.windsend.ui.rust

import java.nio.ByteBuffer
import java.nio.ByteOrder

// One native callback per painted layer. Commands carry final geometry and
// ARGB colors. Only text shaping and drawing use the Android canvas.
internal fun CanvasPort.rasterize(commands: ByteArray) {
    val data = ByteBuffer.wrap(commands).order(ByteOrder.LITTLE_ENDIAN)
    while (data.remaining() >= 28) {
        val kind = data.int
        val tint = data.int
        val x = data.float
        val y = data.float
        val u = data.float
        val v = data.float
        val arg = data.int
        when (kind) {
            1 -> rect(x, y, u, v, Float.fromBits(arg), tint)
            2 -> line(x, y, u, v, Float.fromBits(arg), tint)
            3 -> paragraph(x, y, u, v, tint)
            4 -> {
                if (data.remaining() < 4) return
                val count = data.int
                if (count !in 0..data.remaining()) return
                val start = data.position()
                val content = if (count == 0) "" else String(commands, start, count, Charsets.UTF_8)
                text(content, x, y, u, v, tint, arg)
                data.position(start + count)
            }
            else -> return
        }
    }
}

/** One last frame per native control. Only geometry and ARGB are cached;
 * the canvas, shaped paragraph, focus and clipboard text stay with the view.
 * Multi-command callbacks already carry the complete paint batch. */
internal class ControlFrame {
    private val metrics = FloatArray(6)
    private var flags = 0
    private var fill = 0
    private var ink = 0
    private var edge = 0
    private var operation = -1
    private var tint = 0
    private var shape: FloatArray? = null
    private var commands: ByteArray? = null

    fun begin(kind: Int, samples: FloatArray, background: Int, color: Int, border: Int): Boolean {
        if (operation >= 0 && flags == kind && fill == background && ink == color &&
            edge == border && metrics.contentEquals(samples)) return false
        samples.copyInto(metrics)
        flags = kind
        fill = background
        ink = color
        edge = border
        operation = 0
        commands = null
        return true
    }

    fun batch(bytes: ByteArray) {
        commands = bytes
        operation = 4
    }

    fun record(kind: Int, x: Float, y: Float, u: Float, v: Float, value: Float, color: Int) {
        val op = shape ?: FloatArray(5).also { shape = it }
        op[0] = x
        op[1] = y
        op[2] = u
        op[3] = v
        op[4] = value
        operation = kind
        tint = color
    }

    fun draw(port: CanvasPort) {
        val op = shape
        when (operation) {
            1 -> port.rect(op!![0], op[1], op[2], op[3], op[4], tint)
            2 -> port.line(op!![0], op[1], op[2], op[3], op[4], tint)
            3 -> port.paragraph(op!![0], op[1], op[2], op[3], tint)
            4 -> port.rasterize(checkNotNull(commands))
        }
    }
}
