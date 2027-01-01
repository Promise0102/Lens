package com.doraemon.windsend.ui.rust

import androidx.compose.ui.graphics.luminance
import android.content.Context
import android.animation.ValueAnimator
import android.os.SystemClock
import android.content.res.Resources
import android.graphics.Canvas
import android.graphics.Outline
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewOutlineProvider
import android.widget.TextView
import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.toArgb
import androidx.core.view.ViewCompat
import kotlin.math.roundToInt

/** Shared platform bindings for the Rust feed. Geometry is compiled once
 * per configuration. Long-lived views retain neither content nor activities
 * beyond the list that created them. */
internal class NativeFeed(val context: Context, val res: Resources, colors: ColorScheme) {
    val density = res.displayMetrics.density
    val scale = (res.configuration.fontScale * 1000).roundToInt()
    val rtl = res.configuration.layoutDirection == View.LAYOUT_DIRECTION_RTL
    val spec = RustUi.page(66, intArrayOf(res.configuration.screenWidthDp, scale))
    val painter = RustControlPainter(density)
    val ink = colors.onSurface.toArgb()
    val muted = colors.onSurfaceVariant.toArgb()
    val accent = colors.primary.toArgb()
    val style = PanelStyle(colors.surface.luminance() < .5f, accent, res.configuration.fontScale, rtl)
    val tertiary = colors.tertiary.toArgb()
    val paper = colors.surfaceContainerLow.toArgb()
    val surface = colors.surface.toArgb()
    val edge = colors.outlineVariant.copy(alpha = 0.65f).toArgb()
    val tile = colors.primaryContainer.copy(alpha = 0.55f).toArgb()
    val error = colors.error.toArgb()
    val incoming = colors.surfaceContainerHigh.toArgb()
    val outgoing = colors.primaryContainer.toArgb()
    val onOutgoing = colors.onPrimaryContainer.toArgb()
    val onAccent = colors.onPrimary.toArgb()
    val notice = colors.surfaceContainerHighest.copy(alpha = 0.65f).toArgb()
    val secondary = colors.secondaryContainer.toArgb()
    val onSecondary = colors.onSecondaryContainer.toArgb()
    val banner = colors.secondaryContainer.copy(alpha = 0.55f).toArgb()
    val phone = colors.primary.copy(alpha = 0.14f).toArgb()
    fun px(dp: Int) = (dp * density).roundToInt()
    fun size(index: Int) = px(spec[index])
    fun text(style: Int, tint: Int = ink, heading: Boolean = false) = TextView(context).apply {
        textLocales = res.configuration.locales
        textSize = spec[style].toFloat()
        setTextColor(tint)
        if (heading) ViewCompat.setAccessibilityHeading(this, true)
    }

    fun clip(view: View, radius: Float) {
        view.outlineProvider = object : ViewOutlineProvider() {
            override fun getOutline(v: View, outline: Outline) {
                outline.setRoundRect(0, 0, v.width, v.height, radius)
            }
        }
        view.clipToOutline = true
    }

    inner class Art(var disc: Int = 0) : View(context) {
        private var vector: OverlayGlyph? = null
        private var tint = 0
        private var side = 0
        init { importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO }
        fun bind(name: String, color: Int, iconSize: Int = size(4)) {
            if (vector?.name != name) vector = OverlayGlyph(name, rtl)
            tint = color
            side = iconSize
            invalidate()
        }
        fun action(label: Int, invoke: () -> Unit) {
            contentDescription = res.getString(label)
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
            isFocusable = true
            setOnClickListener { invoke() }
        }
        override fun getAccessibilityClassName(): CharSequence =
            if (isClickable) "android.widget.Button" else super.getAccessibilityClassName()
        override fun drawableStateChanged() {
            super.drawableStateChanged()
            invalidate()
        }
        override fun onDraw(canvas: Canvas) {
            if (isClickable || disc != 0) painter.draw(canvas, this, edge, 4, disc, tint)
            vector?.draw(canvas, width / 2f, height / 2f, minOf(side, width, height), tint)
        }
    }

    inner class Action(label: Int, private val filled: Boolean, perform: () -> Unit) : TextView(context) {
        init {
            text = res.getString(label)
            textLocales = res.configuration.locales
            textSize = spec[8].toFloat()
            minimumHeight = size(3)
            gravity = Gravity.CENTER
            setPadding(size(12), size(10), size(12), size(10))
            setTextColor(if (filled) onAccent else accent)
            isFocusable = true
            setOnClickListener { perform() }
        }
        override fun getAccessibilityClassName(): CharSequence = "android.widget.Button"
        override fun onDraw(canvas: Canvas) {
            painter.draw(canvas, this, edge, if (filled) 1 else 3, if (filled) accent else 0,
                currentTextColor)
            super.onDraw(canvas)
        }
    }

    inner class Spinner : View(context) {
        var progress = -1f
        var tint = accent
        init { minimumHeight = size(19) }
        override fun onDraw(canvas: Canvas) {
            val spin = progress < 0f && ValueAnimator.areAnimatorsEnabled()
            val phase = if (spin) (SystemClock.uptimeMillis() % 1100L) / 1100f else 0f
            val size = spec[14].toFloat()
            val checkpoint = canvas.save()
            canvas.translate((width - size * density) / 2f, (height - size * density) / 2f)
            painter.draw(canvas, this, edge, 12, 0, tint, progress, phase, 3f, size, size)
            canvas.restoreToCount(checkpoint)
            if (spin) postInvalidateOnAnimation()
        }
    }

    inner class Surface(private val tint: Int, private val radius: Int, private val border: Float = 0f) :
        android.widget.LinearLayout(context) {
        init {
            orientation = VERTICAL
            setWillNotDraw(false)
            clip(this, size(radius).toFloat())
        }
        override fun onDraw(canvas: Canvas) {
            painter.draw(canvas, this, edge, 22, tint, ink, phase = spec[radius].toFloat(), stroke = border)
        }
    }

    /** System text and images are measured only after Rust has reserved the
     * auxiliary controls. The same anchors support RTL and stacked controls. */
    inner class Line(
        private val kind: FeedKind, private val lead: View, private val body: View, private val end: View,
        var limit: Int = 0,
    ) : ViewGroup(context) {
        private var coords = IntArray(7)
        init {
            addView(lead)
            addView(body)
            addView(end)
        }
        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            val w = MeasureSpec.getSize(widthMeasureSpec)
            val loose = MeasureSpec.makeMeasureSpec(w, MeasureSpec.AT_MOST)
            val free = MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
            lead.measure(loose, free)
            end.measure(loose, free)
            val frame = FeedGeometry(kind, w, scale, rtl, lead.measuredWidth, lead.measuredHeight,
                end.measuredWidth, end.measuredHeight, limit, density)
            val mode = if (kind == FeedKind.History) MeasureSpec.EXACTLY else MeasureSpec.AT_MOST
            body.measure(MeasureSpec.makeMeasureSpec(frame.maxWidth, mode), free)
            coords = frame.resolve(body.measuredWidth, body.measuredHeight)
            setMeasuredDimension(w, resolveSize(coords[0], heightMeasureSpec))
        }
        override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
            for (i in 0..2) {
                val child = getChildAt(i)
                val x = coords[1 + i*2]
                val y = coords[2 + i*2]
                child.layout(x, y, x + child.measuredWidth, y + child.measuredHeight)
            }
        }
    }
}
