package com.doraemon.windsend.ui.rust

import android.animation.ValueAnimator
import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import android.graphics.Canvas
import android.graphics.Outline
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.os.Build
import android.os.SystemClock
import android.view.Gravity
import android.view.View
import android.view.ViewOutlineProvider
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.FrameLayout
import android.widget.BaseAdapter
import android.widget.ListView
import android.view.MotionEvent
import android.view.ViewGroup
import androidx.core.view.doOnLayout
import android.widget.TextView
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.ui.graphics.toArgb
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import com.doraemon.windsend.platform.AppLocaleManager
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.ui.theme.AppColorSeed
import com.doraemon.windsend.ui.theme.TonalColorSchemeGenerator
import kotlin.math.roundToInt

internal class OverlayContent(
    val label: String = "", val icon: String? = null, val fraction: Float? = null,
    val click: (() -> Unit)? = null,
)

internal fun overlayPeer(resources: Resources, peer: DeviceProfile, click: () -> Unit): OverlayContent {
    val address = when {
        peer.isRelayOnly -> resources.getString(R.string.device_subtitle_relay_only, peer.displayAuthority)
        peer.canUseRelay -> resources.getString(R.string.device_subtitle_with_relay, peer.displayAuthority)
        else -> peer.displayAuthority
    }
    return OverlayContent("${peer.name}\n$address", if (peer.isRelayOnly) "cloud" else "computer", click = click)
}

/** A real Android window adapter shared by standalone activities. Rust emits
 * the tree, styles, icon paths, press/focus paint and progress animation.
 * Android handles font shaping, scrolling, view focus and accessibility. */
internal class RustOverlayWindow(context: Context, private val sheet: Boolean = false) : FrameLayout(context) {
    private val scroller = object : ListView(context) {
        init {
            setItemsCanFocus(true)
            divider = ColorDrawable(android.graphics.Color.TRANSPARENT)
            isVerticalScrollBarEnabled = true
            clipToOutline = true
        }
        // Keep the card and its contents in one render node while dragging.
        override fun draw(canvas: Canvas) {
            val save = canvas.save()
            canvas.translate(scrollX.toFloat(), scrollY.toFloat())
            painter.draw(canvas, this, border, if (sheet) 21 else 22, paper, ink, phase = radius)
            canvas.restoreToCount(save)
            super.draw(canvas)
        }
    }
    private val drag = if (sheet) RustSheetDrag(scroller) else null
    private var outside: (() -> Unit)? = null
    private var exiting = false
    private var generation = 0L
    var isCurrent: (Any) -> Boolean = { true }
    var dark = false
        private set
    private var spec = IntArray(0)
    private var owner: Any? = null
    private data class Viewport(val first: Int, val offsetDp: Float, val focused: Int)
    private var viewport: Viewport? = null
    private var paper = 0
    private var limit = 0
    private var radius = 0f
    private val dp = resources.displayMetrics.density
    private fun px(value: Int) = (dp * value).roundToInt()
    private val painter = RustControlPainter(dp)
    private var settings: AppUiSettings? = null
    private var localized = resources
    private var ink = 0
    private var muted = 0
    private var primary = 0
    private var onPrimary = 0
    private var errorTint = 0
    private var border = 0

    private var resolve: ((Int, Int) -> OverlayContent)? = null
    private val adapter = object : BaseAdapter() {
        override fun getCount() = (spec.size - 7).coerceAtLeast(0) / 6
        override fun getItem(position: Int) = spec[7 + position * 6]
        override fun getItemId(position: Int) = position.toLong()
        override fun getViewTypeCount() = 15
        override fun getItemViewType(position: Int) = spec[9 + position * 6]
        override fun areAllItemsEnabled() = false
        override fun isEnabled(position: Int) = !exiting && (getItemViewType(position) in 2..4 || getItemViewType(position) == 13)
        override fun getView(position: Int, recycled: View?, parent: ViewGroup): View {
            val i = 7 + position * 6
            val style = spec[i + 2]
            val holder = recycled as? FrameLayout ?: FrameLayout(context).apply {
                val width = if (style in 5..9) px(spec[i + 4]) else LayoutParams.MATCH_PARENT
                val height = if (style in 5..11 || style == 14) px(spec[i + 4]) else LayoutParams.WRAP_CONTENT
                addView(Row(context, style), LayoutParams(width, height, Gravity.CENTER))
            }
            val row = holder.getChildAt(0) as Row
            row.minimumHeight = px(spec[i + 4])
            if (spec[i + 3] > 0) row.textSize = spec[i + 3].toFloat()
            val inset = px(spec[i + 5])
            row.setPadding(inset, inset, inset, inset)
            row.update(checkNotNull(resolve).invoke(spec[i], spec[i+1]))
            return holder
        }
    }

    init {
        val anchor = if (sheet) Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL else Gravity.CENTER
        addView(scroller, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT, anchor))
        scroller.adapter = adapter
        scroller.outlineProvider = object : ViewOutlineProvider() {
            override fun getOutline(view: View, outline: Outline) {
                outline.setRoundRect(0, 0, view.width, view.height, radius * dp)
            }
        }
        scroller.elevation = 8f * dp
        ViewCompat.setOnApplyWindowInsetsListener(this) { _, insets ->
            val safe = insets.getInsets(WindowInsetsCompat.Type.systemBars() or
                WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime())
            setPadding(safe.left, safe.top, safe.right, safe.bottom)
            insets
        }
    }

    fun theme(next: AppUiSettings): Resources {
        if (settings == next) return localized
        settings = next
        val config = resources.configuration
        localized = if (Build.VERSION.SDK_INT >= 33) resources else context.createConfigurationContext(
            AppLocaleManager.localizedConfiguration(config, next.appLanguage)).resources
        layoutDirection = localized.configuration.layoutDirection
        val systemDark = config.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
        val plan = RustUi.page(50, intArrayOf(next.themePreference.ordinal, systemDark.bit(),
            next.useDynamicColor.bit(), Build.VERSION.SDK_INT, (next.colorSeed == AppColorSeed.BASELINE).bit()))
        dark = plan[0] != 0
        // Use the same system palette as the main window without mounting a composition.
        val colors = if (plan[1] != 0 && Build.VERSION.SDK_INT >= 31) {
            if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        } else TonalColorSchemeGenerator.generate(next.colorSeed.seedColor, dark, plan[2] != 0)
        paper = colors.surfaceContainerHigh.toArgb()
        ink = colors.onSurface.toArgb()
        muted = colors.onSurfaceVariant.toArgb()
        primary = colors.primary.toArgb()
        onPrimary = colors.onPrimary.toArgb()
        errorTint = colors.error.toArgb()
        border = colors.outline.toArgb()
        return localized
    }

    fun timeout(base: Long, controls: Boolean): Long {
        val manager = context.getSystemService(AccessibilityManager::class.java) ?: return base
        if (Build.VERSION.SDK_INT < 29) {
            return if (controls && manager.isTouchExplorationEnabled) Long.MAX_VALUE else base
        }
        val flags = AccessibilityManager.FLAG_CONTENT_TEXT or AccessibilityManager.FLAG_CONTENT_ICONS or
            (if (controls) AccessibilityManager.FLAG_CONTENT_CONTROLS else 0)
        return manager.getRecommendedTimeoutMillis(base.toInt(), flags).toLong()
    }

    fun restoreViewport(previous: RustOverlayWindow, model: Any) {
        if (previous.owner !== model) return
        val list = previous.scroller
        val offset = (list.getChildAt(0)?.top ?: list.paddingTop) - list.paddingTop
        viewport = Viewport(list.firstVisiblePosition, offset / previous.dp,
            list.findFocus()?.let(list::getPositionForView) ?: -1)
    }

    fun bind(model: Any, tree: IntArray, close: () -> Unit, resolve: (Int, Int) -> OverlayContent) {
        require(tree.size >= 7 && (tree.size - 7) % 6 == 0)
        if (exiting) return
        val initial = owner == null
        val fresh = owner !== model || !tree.contentEquals(spec)
        this.resolve = resolve
        outside = if (tree[0] != 0) close else null
        if (fresh) {
            generation++
            owner = model
            spec = tree
            limit = px(tree[1])
            radius = tree[6].toFloat()
            val margin = px(tree[2])
            (scroller.layoutParams as LayoutParams).setMargins(margin, margin, margin, margin)
            scroller.invalidateOutline()
            scroller.setPadding(px(tree[3]), px(tree[4]), px(tree[3]), px(tree[4]))
            scroller.dividerHeight = px(tree[5])
            if (!initial) drag?.restore()
            if (initial && viewport == null && ValueAnimator.areAnimatorsEnabled()) {
                scroller.doOnLayout {
                    if (!exiting) {
                        if (sheet) scroller.translationY = it.height.toFloat() else scroller.alpha = 0.6f
                        scroller.animate().alpha(1f).translationY(0f).setInterpolator { RustUi.easing(it) }
                            .setDuration(RustUi.motion(28, 0f, 0f, 0f).toLong()).start()
                    }
                }
            }
        }
        setOnClickListener(if (outside != null) OnClickListener { if (isCurrent(model)) outside?.invoke() } else null)
        isClickable = outside != null
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        adapter.notifyDataSetChanged()
        val saved = viewport
        viewport = null
        if (saved != null && saved.first in 0 until adapter.count) {
            scroller.setSelectionFromTop(saved.first, (saved.offsetDp * dp).roundToInt())
            if (saved.focused >= 0) scroller.doOnLayout {
                if (owner === model && isCurrent(model) && !exiting)
                    scroller.getChildAt(saved.focused - scroller.firstVisiblePosition)?.requestFocus()
            }
        } else if (fresh) scroller.setSelection(0)
        if (fresh) requestLayout()
        invalidate()
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (exiting || owner?.let(isCurrent) == false) return true
        val dismiss = outside
        return if (drag != null && dismiss != null) {
            if (event.actionMasked == MotionEvent.ACTION_DOWN) scroller.animate().cancel()
            drag.dispatch(event, dismiss) { super.dispatchTouchEvent(it) }
        } else super.dispatchTouchEvent(event)
    }

    fun hide(complete: () -> Unit) {
        if (exiting) return
        exiting = true
        outside = null
        generation++
        drag?.reset()
        scroller.animate().cancel()
        if (!ValueAnimator.areAnimatorsEnabled() || scroller.height == 0) {
            complete()
            return
        }
        scroller.animate().translationY(height - scroller.top.toFloat())
            .setDuration(RustUi.motion(28, 0f, 0f, 0f).toLong()).setInterpolator { RustUi.easing(it) }
            .withEndAction(complete).start()
    }

    override fun onDetachedFromWindow() {
        drag?.reset()
        scroller.animate().cancel()
        super.onDetachedFromWindow()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val params = scroller.layoutParams as LayoutParams
        val available = MeasureSpec.getSize(widthMeasureSpec) - paddingLeft - paddingRight -
            params.leftMargin - params.rightMargin
        params.width = available.coerceIn(0, limit)
        super.onMeasure(widthMeasureSpec, heightMeasureSpec)
    }

    private inner class Row(context: Context, val style: Int) : TextView(context) {
        private var value = -1f
        private var vector: OverlayGlyph? = null
        private var fill = 0
        private var tint = 0
        init {
            gravity = if (style == 4 || style == 13) Gravity.START or Gravity.CENTER_VERTICAL else Gravity.CENTER
            if (style == 0 || style == 12 || style in 2..4) typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            if (style == 0 || style == 12) {
                ViewCompat.setAccessibilityHeading(this, true)
                accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
            }
            if (style in 5..9 || style == 11 || style == 14) importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
            if (style in 7..9 && ValueAnimator.areAnimatorsEnabled()) {
                scaleX = 0.6f
                scaleY = 0.6f
                animate().scaleX(1f).scaleY(1f).setInterpolator { RustUi.easing(it) }
                    .setDuration(RustUi.motion(28, 0f, 0f, 0f).toLong()).start()
            }
        }

        fun update(item: OverlayContent) {
            fill = when (style) { 2,9 -> primary; 7 -> 0xff138452.toInt(); 8 -> errorTint; else -> paper }
            tint = when (style) { 1,11 -> muted; 12,13 -> errorTint; 2,9 -> onPrimary; 3,5,6,10 -> primary; 7,8 -> -1; else -> ink }
            setTextColor(tint)
            textLocales = localized.configuration.locales
            if (text.toString() != item.label) text = item.label
            value = item.fraction ?: -1f
            val action = item.click
            val bound = generation
            setOnClickListener(if (action == null) null else OnClickListener {
                if (!exiting && bound == generation && owner?.let(isCurrent) == true) action()
            })
            isClickable = action != null
            isFocusable = action != null
            if (vector?.name != item.icon) {
                vector = item.icon?.let { OverlayGlyph(it, layoutDirection == LAYOUT_DIRECTION_RTL) }
            }
            if (style == 4 || style == 13) setPaddingRelative(px(50), paddingTop, px(12), paddingBottom)
            invalidate()
        }

        override fun getAccessibilityClassName(): CharSequence = when {
            isClickable -> "android.widget.Button"
            style == 10 -> "android.widget.ProgressBar"
            else -> super.getAccessibilityClassName()
        }

        override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(info)
            if (style == 10 && value >= 0f) {
                val kind = AccessibilityNodeInfo.RangeInfo.RANGE_TYPE_FLOAT
                val level = value.coerceIn(0f, 1f)
                info.rangeInfo = if (Build.VERSION.SDK_INT >= 30) {
                    AccessibilityNodeInfo.RangeInfo(kind, 0f, 1f, level)
                } else {
                    @Suppress("DEPRECATION")
                    AccessibilityNodeInfo.RangeInfo.obtain(kind, 0f, 1f, level)
                }
            }
        }

        override fun drawableStateChanged() {
            super.drawableStateChanged()
            invalidate()
        }

        override fun onDraw(canvas: Canvas) {
            when (style) {
                14 -> painter.draw(canvas, this, border, 15, 0, tint)
                2,3,4,13 -> painter.draw(canvas, this, border, if (style == 2) 1 else 2, fill, tint)
                7,8,9 -> painter.draw(canvas, this, border, 22, fill, tint, phase = 32f)
                11 -> painter.draw(canvas, this, border, 20, 0, tint)
                5,10 -> {
                    val spin = value < 0f && ValueAnimator.areAnimatorsEnabled()
                    val phase = if (spin) (SystemClock.uptimeMillis() % 1100L) / 1100f else 0f
                    painter.draw(canvas, this, border, if (style == 5) 12 else 11, 0, tint, value, phase, 3f)
                    if (spin) postInvalidateOnAnimation()
                }
            }
            val x = if (style != 4 && style != 13) width / 2f else if (layoutDirection == LAYOUT_DIRECTION_RTL)
                width - px(25).toFloat() else px(25).toFloat()
            vector?.draw(canvas, x, height / 2f, px(if (style == 4 || style == 13) 24 else 36), if (style == 4) primary else tint)
            super.onDraw(canvas)
        }
    }
}

internal class OverlayGlyph(val name: String, rtl: Boolean) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val path = Path()
    init {
        val data = RustUi.glyph(name, rtl)
        require(data.size >= 2)
        paint.strokeWidth = data[0]
        paint.style = if (data[1] == 1f) Paint.Style.FILL else Paint.Style.STROKE
        paint.strokeCap = Paint.Cap.ROUND
        paint.strokeJoin = Paint.Join.ROUND
        var i = 2
        fun next() = data[i++]
        while (i < data.size) {
            when (next().toInt()) {
                0 -> path.moveTo(next(), next())
                1 -> path.lineTo(next(), next())
                2 -> path.addCircle(next(), next(), next(), Path.Direction.CW)
                3 -> {
                    val l = next(); val t = next(); val r = next(); val b = next(); val radius = next()
                    path.addRoundRect(l, t, r, b, radius, radius, Path.Direction.CW)
                }
                4 -> path.arcTo(next(), next(), next(), next(), next(), next(), true)
                5 -> path.cubicTo(next(), next(), next(), next(), next(), next())
                else -> error("Unknown native glyph operation")
            }
        }
    }

    fun draw(canvas: Canvas, x: Float, y: Float, size: Int, color: Int) {
        val count = canvas.save()
        canvas.translate(x - size/2f, y - size/2f)
        canvas.scale(size / 24f, size / 24f)
        paint.color = color
        canvas.drawPath(path, paint)
        canvas.restoreToCount(count)
    }
}
