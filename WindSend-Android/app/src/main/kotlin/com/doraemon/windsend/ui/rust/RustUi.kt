package com.doraemon.windsend.ui.rust

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Typeface
import android.os.SystemClock
import android.text.Layout
import android.text.StaticLayout
import android.text.TextDirectionHeuristics
import android.text.TextPaint
import android.text.TextUtils
import android.util.TypedValue
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat.AccessibilityActionCompat
import android.view.ViewConfiguration
import android.view.accessibility.AccessibilityNodeInfo
import androidx.compose.foundation.LocalIndication
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.ui.unit.dp
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.drawText
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.viewinterop.AndroidView
import org.json.JSONArray
import org.json.JSONObject
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.roundToInt

/** Only the display strings and available actions leave the application layer. */
internal class UiAction(
    val role: String,
    val label: String = "",
    val enabled: Boolean = true,
    val hold: (() -> Unit)? = null,
    val tap: () -> Unit,
) {
    var holdLabel: String? = null
    var description: String? = null
}

internal object RustUi {
    init { System.loadLibrary("lumalink_android") }
    external fun page(kind: Int, state: IntArray): IntArray
    external fun glyph(name: String, rtl: Boolean): FloatArray
    external fun place(kind: Int, sample: Float, slots: IntArray)
    external fun dismiss(offset: Float, velocity: Float, distance: Float, speed: Float): Boolean
    external fun navigate(source: Int, opening: Int): Int
    external fun easing(fraction: Float): Float
    external fun control(kind: Int, metrics: FloatArray, fill: Int, ink: Int, edge: Int, surface: CanvasPort)
    external fun motion(kind: Int, value: Float, elapsed: Float, span: Float): Float
    external fun command(event: Int, flags: Int): Int
    external fun history(kind: Int, flags: Int): Int
    external fun pull(event: Int, delta: Float, state: FloatArray): Int
    external fun panel(handle: Long, data: ByteArray?, now: Long): Long
    external fun frame(handle: Long, event: Int, now: Long, metrics: FloatArray, surface: CanvasPort?): Int
}

@Composable
internal fun CanvasEnvironment(content: @Composable () -> Unit) {
    if (LocalInspectionMode.current) return content()
    CompositionLocalProvider(
        LocalIndication provides RustIndication(MaterialTheme.colorScheme.primary.toArgb()),
        content = content,
    )
}

@Composable
internal fun RustPanel(
    kind: String,
    title: String = "",
    detail: String = "",
    modifier: Modifier = Modifier,
    status: String = "",
    hint: String = "",
    open: Boolean = false,
    selection: Int = if (open) 1 else 0,
    connected: Boolean = false,
    enabled: Boolean = true,
    busy: Boolean = false,
    progress: Float = -1f,
    actions: List<UiAction> = emptyList(),
    fields: List<String> = emptyList(),
    labelWidth: Int = 0,
    glyph: String? = null,
    error: Boolean = false,
    relay: Boolean = false,
    busyDelay: Long = 0L,
) {
    val palette = MaterialTheme.colorScheme
    val fontScale = LocalDensity.current.fontScale
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val theme = PanelStyle(palette.surface.luminance() < 0.5f, palette.primary.toArgb(), fontScale, rtl)
    AndroidView(
        factory = { PanelView(it) },
        modifier = modifier.fillMaxWidth(),
        update = { it.render(theme, kind, title, detail, status, hint, open, selection, connected, enabled,
            busy, progress, actions, fields, labelWidth, glyph, error, relay, busyDelay) },
    )
}

internal class PanelStyle(val dark: Boolean, val accent: Int, val scale: Float, val rtl: Boolean)

internal fun PanelView.render(
    theme: PanelStyle,
    kind: String,
    title: String = "",
    detail: String = "",
    status: String = "",
    hint: String = "",
    open: Boolean = false,
    selection: Int = if (open) 1 else 0,
    connected: Boolean = false,
    enabled: Boolean = true,
    busy: Boolean = false,
    progress: Float = -1f,
    actions: List<UiAction> = emptyList(),
    fields: List<String> = emptyList(),
    labelWidth: Int = 0,
    glyph: String? = null,
    error: Boolean = false,
    relay: Boolean = false,
    busyDelay: Long = 0L,
) {
    val connection = kind == "connection"
    val labels = listOf(title, detail, status, hint) + actions.map { it.label } +
        if (connection) fields else emptyList()
    fun presence(value: String) = if (value.isNotEmpty()) "1" else ""
    val model = JSONObject().apply {
        put("kind", kind)
        put("shaped", true)
        put("rtl", theme.rtl)
        put("relay", relay)
        put("leading", glyph != null)
        if (error) put("error", true)
        put("busyDelay", busyDelay)
        if (labelWidth > 0) put("labelWidth", labelWidth)
        put("title", presence(title))
        put("detail", presence(detail))
        put("status", presence(status))
        put("hint", presence(hint))
        put("open", open)
        put("selection", selection)
        put("busy", busy)
        put("connected", connected)
        put("enabled", enabled)
        put("progress", if (progress.isFinite()) progress else -1f)
        put("dark", theme.dark)
        put("accent", theme.accent)
        if (fields.isNotEmpty()) put("fields", JSONArray(if (connection) fields.map(::presence) else fields))
        put("actions", JSONArray().apply {
            for (a in actions) put(JSONArray().put(a.role).put(presence(a.label)).put(a.enabled).put(a.hold != null))
        })
    }.toString().toByteArray()
    bind(model, theme.scale, actions, labels, kind, selection, glyph, theme.rtl)
}

@Composable
internal fun CanvasTool(
    role: String, description: String, onClick: () -> Unit, enabled: Boolean = true,
) = RustPanel("tool", modifier = Modifier.size(48.dp),
    actions = listOf(UiAction(role, description, enabled, tap = onClick)))

@Composable
internal fun <T> CanvasSegments(
    options: List<Pair<T, String>>,
    selected: T,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    onSelect: (T) -> Unit,
) {
    RustPanel("segments", modifier = modifier, selection = options.indexOfFirst { it.first == selected },
        actions = options.mapIndexed { index, (value, label) ->
            UiAction(index.toString(), label, enabled) { onSelect(value) }
        })
}

/** Thin raster adapter. Geometry, text placement, hit targets and easing live in Rust. */
internal class CanvasPort {
    var canvas: Canvas? = null
    var labels = emptyList<StaticLayout?>()
    var density = 1f
    var leading: OverlayGlyph? = null
    var symbols = emptyList<OverlayGlyph>()
    var target: DrawScope? = null
    var run: TextLayoutResult? = null
    private val brush by lazy(LazyThreadSafetyMode.NONE) { Paint(Paint.ANTI_ALIAS_FLAG) }
    private val font by lazy(LazyThreadSafetyMode.NONE) { TextPaint(Paint.ANTI_ALIAS_FLAG) }
    private val medium by lazy(LazyThreadSafetyMode.NONE) { Typeface.create("sans-serif-medium", Typeface.NORMAL) }

    private var previous: ControlFrame? = null
    private var recording: ControlFrame? = null

    // Only RustUi.control emits geometry-only commands. Never retain a panel
    // frame, which may contain display text or a time-dependent animation.
    internal fun drawControl(kind: Int, samples: FloatArray, fill: Int, ink: Int, edge: Int) {
        val frame = previous ?: ControlFrame().also { previous = it }
        if (!frame.begin(kind, samples, fill, ink, edge)) return frame.draw(this)
        recording = frame
        try {
            RustUi.control(kind, samples, fill, ink, edge, this)
        } catch (failure: Throwable) {
            previous = null
            throw failure
        } finally {
            recording = null
        }
    }

    fun batch(commands: ByteArray) {
        recording?.batch(commands)
        recording = null // nested primitive callbacks must not replace the batch
        rasterize(commands)
    }

    fun paragraph(x: Float, y: Float, width: Float, height: Float, tint: Int) {
        recording?.record(3, x, y, width, height, 0f, tint)
        val text = run ?: return
        target?.clipRect(right = width, bottom = height) {
            drawText(text, color = Color(tint), topLeft = Offset(x, y))
        }
    }

    fun rect(x: Float, y: Float, width: Float, height: Float, radius: Float, tint: Int) {
        recording?.record(1, x, y, width, height, radius, tint)
        brush.color = tint
        canvas?.drawRoundRect(x, y, x + width, y + height, radius, radius, brush)
    }
    fun line(x: Float, y: Float, u: Float, v: Float, stroke: Float, tint: Int) {
        recording?.record(2, x, y, u, v, stroke, tint)
        brush.strokeCap = Paint.Cap.ROUND
        brush.color = tint
        brush.strokeWidth = stroke
        canvas?.drawLine(x, y, u, v, brush)
    }
    fun text(value: String, x: Float, y: Float, width: Float, size: Float, tint: Int, style: Int) {
        if (style and 0x20000 != 0) {
            val id = style and 0xffff
            val glyph = if (id == 0) leading else symbols.getOrNull(id - 1)
            canvas?.let { glyph?.draw(it, x + width / 2f, y, width.toInt(), tint) }
            return
        }
        if (style and 0x10000 != 0) {
            val paragraph = labels.getOrNull((style and 0xffff) ushr 4) ?: return
            val target = canvas ?: return
            val checkpoint = target.save()
            target.translate(x, y - paragraph.height / (2f * density))
            target.scale(1f / density, 1f / density)
            paragraph.paint.color = tint
            paragraph.draw(target)
            target.restoreToCount(checkpoint)
            return
        }
        font.color = tint
        font.textSize = size
        font.typeface = if (style and 1 != 0) medium else Typeface.DEFAULT
        val center = style and 2 != 0
        font.textAlign = if (center) Paint.Align.CENTER else Paint.Align.LEFT
        val truncate = if (style and 4 != 0) TextUtils.TruncateAt.MIDDLE else TextUtils.TruncateAt.END
        val content = TextUtils.ellipsize(value, font, width, truncate)
        canvas?.drawText(content, 0, content.length, if (center) x + width / 2 else x,
            y - (font.ascent() + font.descent()) / 2, font)
    }
}

internal class PanelView(context: Context) : ViewGroup(context) {
    private val dc = CanvasPort()
    private val dp get() = resources.displayMetrics.density
    private var model = byteArrayOf()
    private var actions = emptyList<UiAction>()
    private var metrics = FloatArray(7)
    private var labels = emptyList<String>()
    private var kind = ""
    private var selection = -1
    private var shapedWidth = -1
    private var shapedStyles = IntArray(0)
    private var shapedRtl = false
    private val children = mutableMapOf<String, Target>()
    private var handle = 0L
    private var desiredHeight = 0
    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private val hold = Runnable { dispatchInput(HOLD, null) }

    init { setWillNotDraw(false) }

    // A recycled row cannot keep a pressed action, pending hold or transition
    // from another record whose labels happen to have the same shape.
    fun owner(id: Long) {
        if (tag == id) return
        tag = id
        removeCallbacks(hold)
        if (handle != 0L) handle = RustUi.panel(handle, null, SystemClock.uptimeMillis())
        model = byteArrayOf()
        // Revoke the old descendants, including their accessibility IDs.
        // A delayed activation must never resolve to a recycled row.
        children.values.forEach { it.cancelPendingInputEvents(); it.clearFocus() }
        removeAllViews()
        children.clear()
        kind = ""
        actions = emptyList()
        labels = emptyList()
    }

    fun bind(data: ByteArray, scale: Float, updated: List<UiAction>, strings: List<String>,
             type: String, value: Int, glyph: String?, rtl: Boolean) {
        if (dc.leading?.name != glyph || (glyph != null && rtl != shapedRtl)) {
            dc.leading = glyph?.let { OverlayGlyph(it, rtl) }
            invalidate()
        }
        val sameActions = kind == type && value == selection && actions.size == updated.size && actions.indices.all {
            val old = actions[it]
            val new = updated[it]
            old.role == new.role && old.enabled == new.enabled &&
                old.description == new.description &&
                old.holdLabel == new.holdLabel && (old.hold == null) == (new.hold == null)
        }
        // The native model sees presence bits, never private labels. Cancel a
        // pending press if the visible action changes under the pointer.
        if (handle != 0L && (!sameActions || actions.indices.any { actions[it].label != updated[it].label })) {
            dispatchInput(CANCEL, null)
        }
        actions = updated
        val sameLabels = labels == strings
        if (sameActions && sameLabels && model.contentEquals(data) && metrics[2] == scale) return
        val notice = type == "notice" || type == "title_notice"
        if (!sameActions || rtl != shapedRtl) {
            dc.symbols = if (notice || type == "result_copy" || type == "result_failure" || type == "toolbar" ||
                type == "options" || type == "draft_head" || type == "draft_send")
                updated.map { OverlayGlyph(it.role, rtl) } else emptyList()
            accessibilityLiveRegion = if (notice || type == "draft_head") ACCESSIBILITY_LIVE_REGION_POLITE else ACCESSIBILITY_LIVE_REGION_NONE
        }
        kind = type
        selection = value
        shapedWidth = -1
        labels = strings
        val size = 7 + strings.size * 3 + 4 * actions.size
        if (metrics.size != size) metrics = FloatArray(size)
        if (!sameActions || !sameLabels) {
            // Button groups can contain more than one button of a given style.
            val roles = actions.mapIndexed { i, a -> if (kind == "actions") i.toString() else a.role }
            for (old in children.keys - roles.toSet()) removeView(children.remove(old))
            val summary = labels.take(4).filter { it.isNotBlank() }.joinToString(", ")
            contentDescription = summary.takeIf { it.isNotEmpty() && "open" !in roles && "main" !in roles }
            ViewCompat.setAccessibilityHeading(this, contentDescription != null && labels[0].isNotBlank() &&
                (kind == "prompt" || kind == "header" || kind == "toolbar" || kind == "draft_head" || kind == "empty" || kind.startsWith("history_")))
            actions.forEachIndexed { i, a ->
                val child = children.getOrPut(roles[i]) { Target().also { addView(it) } }
                val name = when {
                    kind == "connection" -> a.label + ", " + labels[4 + actions.size + i]
                    a.role == "open" || a.role == "main" && a.label.isBlank() -> summary
                    else -> a.label
                }
                child.bind(i, a, a.description ?: name)
            }
        }
        metrics[2] = scale
        model = data
        if (isAttachedToWindow) handle = RustUi.panel(handle, data, SystemClock.uptimeMillis())
        requestLayout()
        invalidate()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        handle = RustUi.panel(handle, model, SystemClock.uptimeMillis())
        requestLayout()
    }

    override fun onDetachedFromWindow() {
        removeCallbacks(hold)
        handle = RustUi.panel(handle, null, SystemClock.uptimeMillis())
        super.onDetachedFromWindow()
    }

    private fun frame(px: Int = width, port: CanvasPort? = null, event: Int = DRAW, e: MotionEvent? = null): Int {
        val now = SystemClock.uptimeMillis()
        metrics[0] = px / dp
        metrics[1] = height / dp
        metrics[3] = slop / dp
        metrics[4] = if (ValueAnimator.areAnimatorsEnabled()) 1f else 0f
        metrics[5] = (e?.x ?: 0f) / dp
        metrics[6] = (e?.y ?: 0f) / dp
        if (handle != 0L) return RustUi.frame(handle, event, now, metrics, port)
        // Detached pre-measurement must not keep native state alive.
        val temporary = RustUi.panel(0L, model, now)
        return try { RustUi.frame(temporary, event, now, metrics, port) }
        finally { RustUi.panel(temporary, null, now) }
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val span = MeasureSpec.getSize(widthMeasureSpec)
        val w = if (MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.UNSPECIFIED) maxOf(span, minimumWidth) else span
        if (w != shapedWidth) shape(w)
        desiredHeight = ceil(abs(frame(w, event = MEASURE)) * dp).toInt()
        setMeasuredDimension(w, resolveSize(desiredHeight, heightMeasureSpec))
        for (child in children.values) child.place(7 + 3 * labels.size + 4 * child.index)
    }

    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {
        for (child in children.values)
            child.layout(child.leftEdge, child.topEdge, child.leftEdge + child.measuredWidth, child.topEdge + child.measuredHeight)
    }

    // Text is shaped once for the actual width. A remeasure during an
    // animation reuses these layouts and never re-encodes a filename.
    private fun shape(w: Int) {
        frame(w, event = PROBE)
        val rtl = layoutDirection == LAYOUT_DIRECTION_RTL
        val old = dc.labels.takeIf { rtl == shapedRtl && dp == dc.density }
        shapedRtl = rtl
        if (shapedStyles.size != labels.size) shapedStyles = IntArray(labels.size) { -1 }
        dc.density = dp
        dc.labels = labels.mapIndexed { i, text ->
            val start = 7 + 3*i
            val width = (metrics[start] * dp).toInt()
            val style = metrics[start+2].toInt()
            metrics[start] = 0f
            if (text.isEmpty() || width <= 0) return@mapIndexed null
            val px = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, metrics[start+1], resources.displayMetrics)
            // Progress and byte counters may update independently. Reuse
            // each unchanged layout, scoped to this view and display.
            val previous = old?.getOrNull(i)
            if (previous != null && shapedStyles[i] == style && previous.width == width &&
                previous.paint.textSize == px && TextUtils.equals(previous.text, text)) {
                metrics[start] = previous.height / dp
                return@mapIndexed previous
            }
            shapedStyles[i] = style
            val paint = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
                textSize = px
                if (style == 128) typeface = Typeface.MONOSPACE
                else if (style and 1 != 0) typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
            }
            val builder = StaticLayout.Builder.obtain(text, 0, text.length, paint, width)
                .setAlignment(if (style and 2 != 0) Layout.Alignment.ALIGN_CENTER else Layout.Alignment.ALIGN_NORMAL)
                .setTextDirection(if (rtl) TextDirectionHeuristics.RTL else TextDirectionHeuristics.FIRSTSTRONG_LTR)
            if (style and 112 != 0) builder.setMaxLines((style and 112) ushr 4).setEllipsize(TextUtils.TruncateAt.END)
            else if (style and 8 != 0) builder.setMaxLines(1).setEllipsize(
                if (style and 4 != 0) TextUtils.TruncateAt.MIDDLE else TextUtils.TruncateAt.END)
            builder.build().also { metrics[start] = it.height / dp }
        }
        shapedWidth = w
    }

    override fun onRtlPropertiesChanged(layoutDirection: Int) {
        super.onRtlPropertiesChanged(layoutDirection)
        shapedWidth = -1
    }

    // Keep ordinary touch on the Rust gesture path. Native descendants give
    // keyboard users and accessibility services the same per-action bounds.
    override fun onInterceptTouchEvent(ev: MotionEvent) = children.isNotEmpty()

    private inner class Target : View(context) {
        var index = 0
        var leftEdge = 0
        var topEdge = 0
        private val painter = RustControlPainter(dp)
        private var toggle = false
        fun bind(position: Int, a: UiAction, name: String) {
            index = position
            contentDescription = name
            importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
            toggle = a.role == "live" || a.role == "main" && (kind == "switch" || kind == "toggle" || kind == "check")
            isSelected = (kind == "segments" && selection == position) || (kind == "home_menu" && !a.enabled)
            isEnabled = a.enabled
            setOnClickListener { if (live()) actions[index].tap() }
            setOnLongClickListener(if (a.hold == null) null else OnLongClickListener { hold() })
            isLongClickable = a.hold != null
            if (a.hold == null) ViewCompat.removeAccessibilityAction(this, AccessibilityActionCompat.ACTION_LONG_CLICK.id)
            else ViewCompat.replaceAccessibilityAction(this, AccessibilityActionCompat.ACTION_LONG_CLICK, a.holdLabel) { _, _ -> hold() }
            isFocusable = a.enabled
        }
        private fun live() = parent === this@PanelView && isShown && isEnabled && actions.getOrNull(index)?.enabled == true
        private fun hold(): Boolean {
            if (!live()) return false
            actions[index].hold?.invoke() ?: return false
            return true
        }
        fun place(start: Int) {
            fun px(i: Int) = (metrics[start+i]*dp).roundToInt()
            leftEdge = px(0)
            topEdge = px(1)
            val w = px(2)
            val h = px(3)
            visibility = if (w > 0 && h > 0) VISIBLE else INVISIBLE
            measure(MeasureSpec.makeMeasureSpec(w, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(h, MeasureSpec.EXACTLY))
        }
        override fun getAccessibilityClassName() = when {
            kind == "check" -> "android.widget.CheckBox"
            toggle -> "android.widget.Switch"
            kind == "segments" -> "android.widget.RadioButton"
            else -> "android.widget.Button"
        }
        override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(info)
            if (toggle || kind == "segments") {
                info.isCheckable = true
                val checked = if (toggle) selection != 0 else isSelected
                AccessibilityNodeInfoCompat.wrap(info).setChecked(
                    if (checked) AccessibilityNodeInfoCompat.CHECKED_STATE_TRUE
                    else AccessibilityNodeInfoCompat.CHECKED_STATE_FALSE)
            }
        }
        override fun drawableStateChanged() { super.drawableStateChanged(); invalidate() }
        override fun onDraw(canvas: Canvas) {
            if (isFocused || isPressed) painter.draw(canvas, this, 0, 24, 0, 0xff8797ff.toInt(), 1f, 1f)
        }
    }
    override fun onDraw(canvas: Canvas) {
        val save = canvas.save()
        try {
            canvas.scale(dp, dp)
            dc.canvas = canvas
            val extent = frame(width, dc)
            if (ceil(abs(extent) * dp).toInt() != desiredHeight) requestLayout()
            if (extent < 0) postInvalidateOnAnimation()
        } finally {
            dc.canvas = null
            canvas.restoreToCount(save)
        }
    }
    override fun onTouchEvent(event: MotionEvent): Boolean {
        val kind = when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> DOWN
            MotionEvent.ACTION_MOVE -> MOVE
            MotionEvent.ACTION_UP -> UP
            MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_POINTER_DOWN -> CANCEL
            else -> return true
        }
        return dispatchInput(kind, event)
    }

    private fun dispatchInput(kind: Int, event: MotionEvent?): Boolean {
        val effects = frame(event = INPUT or kind, e = event)
        if (effects and STOP_TIMER != 0) removeCallbacks(hold)
        if (effects and START_TIMER != 0) postDelayed(hold, ViewConfiguration.getLongPressTimeout().toLong())
        if (effects and INVALIDATE != 0) invalidate()
        val action = actions.getOrNull((effects ushr 8) - 1)?.takeIf { it.enabled }
        if (effects and CLICK != 0 && action != null) {
            performClick()
            action.tap()
        }
        if (effects and LONG_CLICK != 0 && action?.hold != null) {
            performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            action.hold.invoke()
        }
        return effects and HANDLED != 0
    }

    override fun performClick(): Boolean { super.performClick(); return true }

    private companion object {
        const val DRAW = 0
        const val DOWN = 1
        const val MOVE = 2
        const val UP = 3
        const val HOLD = 4
        const val CANCEL = 5
        const val INPUT = 0x100
        const val PROBE = 0x200
        const val MEASURE = 0x400
        const val HANDLED = 1
        const val INVALIDATE = 2
        const val STOP_TIMER = 4
        const val START_TIMER = 8
        const val CLICK = 16
        const val LONG_CLICK = 32
    }
}
