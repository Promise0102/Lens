package com.doraemon.windsend.ui.rust

import android.graphics.Canvas
import android.text.InputType
import android.text.method.PasswordTransformationMethod
import android.view.Gravity
import android.view.View
import android.view.inputmethod.EditorInfo
import android.widget.LinearLayout
import androidx.core.widget.doAfterTextChanged
import com.doraemon.windsend.R

internal enum class FieldId { Name, MatchedName, Host, Port, Secret, Certificate }

internal class Field(
    val id: FieldId, val label: Int, val value: String, val enabled: Boolean = true,
    val hint: Int = 0, val focus: Boolean = false, val edit: (String) -> Unit,
)
internal class Fields(vararg val entries: Field) : PromptNode

/** A field is keyed by meaning, never by row index or by its current text.
 * Never put an endpoint or secret in a panel JSON model or saved state. */
internal class InputLane(
    private val feed: NativeFeed, group: Fields, private val metrics: IntArray,
) : LinearLayout(feed.context) {
    private val res = feed.res
    private fun size(index: Int) = feed.px(metrics[index])
    private val fields = group.entries.map { Cell(it.id) }
    init {
        orientation = HORIZONTAL
        for ((index, cell) in fields.withIndex()) {
            val params = if (index == 0) LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f)
                else LayoutParams(size(6), LayoutParams.WRAP_CONTENT).apply { marginStart = size(5) }
            addView(cell, params)
        }
    }

    fun bind(group: Fields) {
        group.entries.forEachIndexed { i, item -> fields[i].bind(item) }
    }

    private inner class Cell(val key: FieldId) : LinearLayout(feed.context) {
        private var owner: Field? = null
        private var binding = false
        private val label = feed.text(6, feed.muted)
        private val secret = key == FieldId.Secret
        private val show = if (secret) feed.Art() else null
        private val editor = object : TaggedEditor(feed.context) {
            override val allowClipboard get() = !secret || transformationMethod == null
            override fun onDraw(canvas: Canvas) {
                val saved = canvas.save()
                canvas.translate(scrollX.toFloat(), scrollY.toFloat())
                val color = if (isFocused) feed.accent else feed.edge
                feed.painter.draw(canvas, this, color, 7, feed.incoming, color, if (isFocused) 1f else 0f)
                canvas.restoreToCount(saved)
                super.onDraw(canvas)
            }
        }

        init {
            orientation = VERTICAL
            editor.apply {
                id = View.generateViewId()
                label.labelFor = id
                background = null
                isSaveEnabled = false
                importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
                textLocales = res.configuration.locales
                textSize = metrics[3].toFloat()
                setTextColor(feed.ink)
                setHintTextColor(feed.muted)
                val inset = size(1)
                setPadding(inset, inset, inset, inset)
                val multi = key == FieldId.Certificate
                setSingleLine(!multi)
                inputType = when (key) {
                    FieldId.Port -> InputType.TYPE_CLASS_NUMBER
                    FieldId.Host -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI or
                        InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                    FieldId.Secret -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD or
                        InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                    FieldId.Certificate -> InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE or
                        InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                    else -> InputType.TYPE_CLASS_TEXT
                }
                if (multi) {
                    minLines = metrics[7]
                    maxLines = metrics[8]
                }
                minimumHeight = size(0)
                imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING or
                    if (multi) EditorInfo.IME_ACTION_NONE else EditorInfo.IME_ACTION_NEXT
                doAfterTextChanged {
                    if (!binding && isAttachedToWindow && isEnabled) owner?.edit?.invoke(it.toString())
                }
            }
            label.textSize = metrics[2].toFloat()
            addView(label)
            val lane = LinearLayout(context).apply { gravity = Gravity.CENTER_VERTICAL }
            lane.addView(editor, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
            if (show != null) {
                lane.addView(show, size(4), size(4))
                visibilityButton(true)
            }
            addView(lane, LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT)
        }

        private fun visibilityButton(hidden: Boolean) {
            val button = show ?: return
            val start = editor.selectionStart
            val end = editor.selectionEnd
            editor.transformationMethod = if (hidden) PasswordTransformationMethod.getInstance() else null
            if (start >= 0 && end >= 0) editor.setSelection(start, end)
            button.bind(if (hidden) "visibility" else "visibility_off", feed.muted)
            button.action(if (hidden) R.string.pairing_toggle_secret_show else R.string.pairing_toggle_secret_hide) {
                if (button.isAttachedToWindow && button.isEnabled) visibilityButton(!hidden)
            }
        }

        fun bind(state: Field) {
            check(state.id == key)
            val focus = state.focus && owner?.focus != true
            owner = state
            label.text = res.getString(state.label)
            editor.hint = if (state.hint != 0) res.getString(state.hint) else null
            editor.isEnabled = state.enabled
            show?.isEnabled = state.enabled
            // Avoid replacing Editable during IME composition or cursor changes.
            if (!android.text.TextUtils.equals(editor.text, state.value)) {
                binding = true
                try {
                    editor.setText(state.value)
                    editor.setSelection(editor.length())
                } finally { binding = false }
            }
            if (focus) editor.post {
                if (owner?.focus == true && editor.isAttachedToWindow && editor.isEnabled) editor.requestFocus()
            }
        }
    }
}
