package com.doraemon.windsend.ui.settings

import android.animation.ValueAnimator
import android.app.Dialog
import android.content.Context
import android.content.res.Resources
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.os.Build
import android.os.SystemClock
import android.text.InputFilter
import android.text.InputType
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams
import android.view.Window
import android.view.WindowManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.toArgb
import androidx.core.view.ViewCompat
import androidx.core.widget.doAfterTextChanged
import com.doraemon.windsend.R
import com.doraemon.windsend.ui.rust.RustControlPainter
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.Setting
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.cancel
import kotlin.math.roundToInt

internal enum class FormRole {
    Title, Hint, Field, Reset, Cancel, Save, Option, Divider, App, Scanning, Empty,
    Invalid, Unavailable, Detected, Close, Label,
}

internal class FormItem(val text: String = "", val click: (() -> Unit)? = null)

/** The modal tree and enabled states come from Rust. Keep the same native
 * editor and radio nodes while text changes or PackageManager results arrive. */
internal class SettingsFormWindow(
    context: Context,
    val res: Resources,
    val setting: Setting,
    colors: ColorScheme,
    private val close: () -> Unit,
) : Dialog(context) {
    val scope = MainScope()
    private val dp = res.displayMetrics.density
    private val painter = RustControlPainter(dp)
    private val paper = colors.surfaceContainerHigh.toArgb()
    private val ink = colors.onSurface.toArgb()
    private val muted = colors.onSurfaceVariant.toArgb()
    private val primary = colors.primary.toArgb()
    private val onPrimary = colors.onPrimary.toArgb()
    private val errorTint = colors.error.toArgb()
    private val edge = colors.outlineVariant.toArgb()
    private var active = true
    private var back: (() -> Unit)? = null
    private var onEdit: ((String) -> Unit)? = null
    private var widthLimit = 0
    private var nested = false

    private fun px(dpValue: Int) = (dp * dpValue).roundToInt()
    private val body = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        layoutDirection = res.configuration.layoutDirection
    }
    private val scroll = object : ScrollView(context) {
        init {
            addView(body, LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT)
            layoutDirection = res.configuration.layoutDirection
        }
        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            val available = (MeasureSpec.getSize(widthMeasureSpec) - px(32)).coerceAtLeast(0)
            val width = if (MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.UNSPECIFIED) widthLimit
                else minOf(widthLimit, available)
            super.onMeasure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), heightMeasureSpec)
        }
        override fun draw(canvas: Canvas) {
            val save = canvas.save()
            canvas.translate(scrollX.toFloat(), scrollY.toFloat())
            painter.draw(canvas, this, edge, 6, paper, ink)
            canvas.restoreToCount(save)
            super.draw(canvas)
        }
    }

    init {
        requestWindowFeature(Window.FEATURE_NO_TITLE)
        window?.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
        @Suppress("DEPRECATION")
        window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE)
        setContentView(scroll, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT))
        setCanceledOnTouchOutside(true)
    }

    override fun cancel() {
        if (!active) return
        val returnToOptions = back
        if (returnToOptions != null) returnToOptions() else finish {}
    }

    fun finish(action: () -> Unit) {
        if (!active) return
        dispose()
        close()
        action()
    }

    fun dispose() {
        if (!active) return
        active = false
        scope.cancel()
        onEdit = null
        back = null
        dismiss()
    }

    fun tree(vararg values: Int) = RustUi.page(60, intArrayOf(setting.ordinal) + values)

    fun render(scene: IntArray, title: Int, draft: String = "", onChange: ((String) -> Unit)? = null,
        parent: (() -> Unit)? = null, item: (FormRole, Int, Int) -> FormItem) {
        if (!active) return
        require(scene.size >= 12 && scene.size % 6 == 0)
        back = parent
        onEdit = onChange
        widthLimit = px(scene[0])
        val inset = px(scene[1])
        body.setPadding(inset, inset, inset, inset)
        val old = HashMap<Any, View>()
        for (i in 0 until body.childCount) body.getChildAt(i).let { old[it.tag] = it }
        val views = ArrayList<View>(scene.size / 6)
        val heading = res.getString(title)
        setTitle(heading)
        for (offset in 6 until scene.size step 6) {
            val role = FormRole.entries[scene[offset]]
            val index = scene[offset + 1]
            val state = scene[offset + 2]
            val key = role to index
            val row = old.remove(key) ?: when (role) {
                FormRole.Field -> Editor()
                else -> Label(role)
            }.apply { tag = key }
            val minHeight = px(scene[offset + 4])
            if (row.minimumHeight != minHeight) row.minimumHeight = minHeight
            val padding = px(scene[offset + 5])
            row.setPaddingRelative(padding, padding, padding, padding)
            if (row is TextView && scene[offset + 3] > 0) row.textSize = scene[offset + 3].toFloat()
            if (row is Editor) row.bind(draft, heading, state != 0)
            if (row is Label) {
                val entry = when (role) {
                    FormRole.Title -> FormItem(heading)
                    FormRole.Cancel -> FormItem(res.getString(R.string.common_cancel), ::cancel)
                    FormRole.Close -> FormItem(res.getString(R.string.common_close), ::cancel)
                    FormRole.Divider -> FormItem()
                    else -> item(role, index, state)
                }
                row.bind(entry, state)
            }
            views.add(row)
        }
        views.filterIsInstance<Editor>().singleOrNull()?.let { field ->
            val label = if (setting == Setting.Picker) FormRole.Label else FormRole.Title
            views.firstOrNull { it.tag == (label to 0) }?.labelFor = field.id
        }
        old.values.forEach(body::removeView)
        for ((position, view) in views.withIndex()) {
            if (body.getChildAt(position) === view) continue
            if (view.parent === body) body.removeView(view)
            val lp = LinearLayout.LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT)
            if (position != 0) lp.topMargin = px(scene[2])
            body.addView(view, position, lp)
        }
        val child = scene[5] != 0
        if (child != nested) {
            nested = child
            val focus = if (child) views.firstOrNull { it is Editor }
                else views.firstOrNull { it.tag == (FormRole.Option to -1) }
            focus?.post { if (active && focus.parent === body) focus.requestFocus() }
        }
    }

    private inner class Editor : EditText(context) {
        private var binding = false
        private var invalid = false
        init {
            id = View.generateViewId()
            background = null
            isSaveEnabled = false
            importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
            setTextColor(ink)
            setHintTextColor(muted)
            setSingleLine()
            inputType = when (setting) {
                Setting.RetentionDays, Setting.RetentionCount -> {
                    filters = arrayOf(InputFilter.LengthFilter(7))
                    InputType.TYPE_CLASS_NUMBER
                }
                Setting.Picker -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                else -> InputType.TYPE_CLASS_TEXT
            }
            imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_ACTION_DONE
            doAfterTextChanged { if (!binding && active && parent === body) onEdit?.invoke(it.toString()) }
        }
        fun bind(draft: String, title: String, invalid: Boolean) {
            this.invalid = invalid
            hint = if (setting == Setting.Picker) res.getString(R.string.settings_file_picker_package_hint) else title
            if (text.toString() != draft) {
                binding = true
                try { setText(draft); setSelection(length()) } finally { binding = false }
            }
            invalidate()
        }
        override fun onDraw(canvas: Canvas) {
            val saved = canvas.save()
            canvas.translate(scrollX.toFloat(), scrollY.toFloat())
            val border = if (invalid) errorTint else if (isFocused) primary else edge
            painter.draw(canvas, this, border, 7, paper, border, if (isFocused) 1f else 0f)
            canvas.restoreToCount(saved)
            super.onDraw(canvas)
        }
    }

    private inner class Label(private val role: FormRole) : TextView(context) {
        private val radio = role == FormRole.Option || role == FormRole.App
        private var chosen = false
        init {
            textLocales = res.configuration.locales
            if (role == FormRole.Title) {
                typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
                ViewCompat.setAccessibilityHeading(this, true)
            }
            if (role == FormRole.Invalid || role == FormRole.Unavailable || role == FormRole.Scanning)
                accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
            if (role == FormRole.Divider) {
                includeFontPadding = false
                height = px(1)
                importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
            }
        }
        fun bind(entry: FormItem, state: Int) {
            chosen = state and 1 != 0
            if (text.toString() != entry.text) text = entry.text
            val action = entry.click
            setOnClickListener(if (action == null) null else OnClickListener {
                if (active && parent === body && isEnabled) action()
            })
            isEnabled = role != FormRole.Save || chosen
            isClickable = action != null
            isFocusable = isClickable
            alpha = if (isEnabled) 1f else DISABLED_CONTENT_ALPHA
            gravity = if (radio || !isClickable) Gravity.START or Gravity.CENTER_VERTICAL else Gravity.CENTER
            val tint = when (role) {
                FormRole.Save -> onPrimary
                FormRole.Title, FormRole.Option, FormRole.App -> ink
                FormRole.Invalid -> errorTint
                FormRole.Hint, FormRole.Empty, FormRole.Scanning, FormRole.Unavailable -> muted
                else -> primary
            }
            setTextColor(tint)
            if (radio || role == FormRole.Scanning) setPaddingRelative(px(42), paddingTop, paddingEnd, paddingBottom)
            invalidate()
        }

        override fun getAccessibilityClassName(): CharSequence = when {
            radio -> "android.widget.RadioButton"
            isClickable -> "android.widget.Button"
            else -> super.getAccessibilityClassName()
        }

        override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(info)
            if (radio) {
                info.isCheckable = true
                if (Build.VERSION.SDK_INT >= 36) {
                    info.setChecked(if (chosen) AccessibilityNodeInfo.CHECKED_STATE_TRUE else AccessibilityNodeInfo.CHECKED_STATE_FALSE)
                } else {
                    @Suppress("DEPRECATION")
                    info.isChecked = chosen
                }
            }
        }

        override fun onDraw(canvas: Canvas) {
            if (role == FormRole.Divider) {
                painter.draw(canvas, this, edge, 15, paper, ink)
                return
            }
            if (isClickable) {
                val fill = role == FormRole.Save
                painter.draw(canvas, this, edge, if (fill) 1 else 3, if (fill) primary else paper, currentTextColor)
            }
            if (radio || role == FormRole.Scanning) {
                val saved = canvas.save()
                val x = if (layoutDirection == View.LAYOUT_DIRECTION_RTL) width - px(32) else px(8)
                canvas.translate(x.toFloat(), height / 2f - px(12))
                val spin = !radio && ValueAnimator.areAnimatorsEnabled()
                val phase = if (spin) (SystemClock.uptimeMillis() % 1100L) / 1100f else 0f
                painter.draw(canvas, this, if (chosen) primary else muted, if (radio) 8 else 12,
                    paper, primary, if (!radio) -1f else if (chosen) 1f else 0f, phase, 2f, 24f, 24f)
                canvas.restoreToCount(saved)
                if (spin) postInvalidateOnAnimation()
            }
            super.onDraw(canvas)
        }
    }
}
