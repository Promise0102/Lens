package com.doraemon.windsend.ui.device

import android.content.Context
import android.content.res.Resources
import android.graphics.Canvas
import android.graphics.Typeface
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import android.widget.TextView
import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.toArgb
import androidx.core.view.ViewCompat
import com.doraemon.windsend.R
import com.doraemon.windsend.ui.rust.OverlayGlyph
import com.doraemon.windsend.ui.rust.RustControlPainter
import kotlin.math.roundToInt

/** Android text, input, traversal and accessibility bridge for the device pages.
 * The first six slots are the common toolbar and content bounds from Rust. */
internal abstract class DevicePage(
    context: Context, protected val res: Resources, colors: ColorScheme, title: Int,
) : LinearLayout(context) {
    protected val density = res.displayMetrics.density
    protected fun px(dp: Int) = (density * dp).roundToInt()
    protected val ink = colors.onSurface.toArgb()
    protected val muted = colors.onSurfaceVariant.toArgb()
    protected val accent = colors.primary.toArgb()
    protected val edge = colors.outlineVariant.toArgb()
    protected val paper = colors.surfaceContainerLow.toArgb()
    protected val raised = colors.surfaceContainerHighest.toArgb()
    protected val errorTint = colors.error.toArgb()
    protected val painter = RustControlPainter(density)
    protected var current = false
        private set
    private val toolbar = LinearLayout(context)
    private val heading = label(res.getString(title), ink, heading = true)
    private val back = Icon("back", R.string.common_back)
    private val save = Icon("check", R.string.common_save)
    private var maxWidth = 0
    private var onBack: () -> Unit = {}

    init {
        setBackgroundColor(colors.surface.toArgb())
        orientation = VERTICAL
        gravity = Gravity.CENTER_HORIZONTAL
        layoutDirection = res.configuration.layoutDirection
        toolbar.gravity = Gravity.CENTER_VERTICAL
        toolbar.addView(back)
        toolbar.addView(heading, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
        toolbar.addView(save)
        addView(toolbar, LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT)
        back.setOnClickListener { if (current) onBack() }
        save.setOnClickListener { if (current) confirm() }
    }

    protected abstract fun confirm()
    protected fun finishPage() = onBack()

    protected fun bindOwner(active: Boolean, back: () -> Unit) {
        onBack = back
        current = active
        importantForAccessibility = if (active) IMPORTANT_FOR_ACCESSIBILITY_AUTO
            else IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        descendantFocusability = if (active) FOCUS_AFTER_DESCENDANTS else FOCUS_BLOCK_DESCENDANTS
        if (!active && hasFocus()) clearFocus()
    }

    protected fun chrome(spec: IntArray) {
        toolbar.minimumHeight = px(spec[0])
        maxWidth = px(spec[3])
        heading.textSize = spec[2].toFloat()
        val size = px(spec[1])
        for (action in listOf(back, save)) {
            val params = action.layoutParams
            params.width = size
            params.height = size
            action.layoutParams = params
        }
        save.visibility = if (spec[5] == 0) INVISIBLE else VISIBLE
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val available = minOf(MeasureSpec.getSize(widthMeasureSpec), maxWidth)
        for (index in 1 until childCount) getChildAt(index).layoutParams.width = available
        super.onMeasure(widthMeasureSpec, heightMeasureSpec)
    }

    protected fun label(value: String, tint: Int, heading: Boolean = false) =
        TextView(context).apply {
            text = value
            textLocales = res.configuration.locales
            setTextColor(tint)
            if (heading) {
                ViewCompat.setAccessibilityHeading(this, true)
                typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            }
        }

    protected inner class Icon(name: String, description: Int = 0) : View(context) {
        private var glyph = OverlayGlyph(name, res.configuration.layoutDirection == LAYOUT_DIRECTION_RTL)
        init {
            if (description != 0) contentDescription = res.getString(description)
            else importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        }
        fun show(name: String) {
            if (glyph.name == name) return
            glyph = OverlayGlyph(name, res.configuration.layoutDirection == LAYOUT_DIRECTION_RTL)
            invalidate()
        }
        override fun setOnClickListener(listener: OnClickListener?) {
            super.setOnClickListener(listener)
            isFocusable = listener != null
        }
        override fun getAccessibilityClassName(): CharSequence =
            if (isClickable) "android.widget.Button" else super.getAccessibilityClassName()
        override fun drawableStateChanged() {
            super.drawableStateChanged()
            invalidate()
        }
        override fun onDraw(canvas: Canvas) {
            if (isClickable) painter.draw(canvas, this, edge, 4, 0, accent)
            glyph.draw(canvas, width / 2f, height / 2f, px(24), if (isEnabled) accent else muted)
        }
    }
}
