package com.doraemon.windsend.ui.device

import android.content.Context
import com.doraemon.windsend.ui.rust.TaggedEditor
import android.os.Build
import android.text.InputType
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import androidx.compose.ui.text.TextRange
import androidx.core.view.SoftwareKeyboardControllerCompat
import androidx.core.view.doOnLayout
import androidx.core.widget.TextViewCompat
import androidx.core.widget.doAfterTextChanged

/** Android owns only the editable buffer, undo chain and IME connection. */
internal class DraftEditor(context: Context, private val state: TextComposerState) : TaggedEditor(context), ComposerDraft {
    init {
        isSaveEnabled = false
        importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO
        background = null
        setPadding(0, 0, 0, 0)
        gravity = Gravity.START or Gravity.TOP
        inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
        imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI
        includeFontPadding = false
        state.attach(this)
        doAfterTextChanged { if (state.owns(this)) state.onTextChanged() }
        doOnLayout {
            if (isEnabled && isAttachedToWindow && state.owns(this) && requestFocus())
                SoftwareKeyboardControllerCompat(this).show()
        }
    }

    fun release() = state.detach(this)

    fun bind(visible: Boolean, foreground: Int, muted: Int, accent: Int, selectionColor: Int,
             size: Float, spacing: Float, line: Int, description: String) {
        isEnabled = visible
        if (textSize != size) setTextSize(TypedValue.COMPLEX_UNIT_PX, size)
        if (lineHeight != line) TextViewCompat.setLineHeight(this, line)
        if (letterSpacing != spacing) letterSpacing = spacing
        if (hint != description) hint = description
        setTextColor(foreground)
        setHintTextColor(muted)
        highlightColor = selectionColor
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) textCursorDrawable?.mutate()?.setTint(accent)
    }

    override val content: CharSequence get() = text
    override val selection: TextRange get() = TextRange(
        selectionStart.coerceIn(0, length()), selectionEnd.coerceIn(0, length()))

    override fun restore(snapshot: DraftSnapshot) {
        setText(snapshot.text)
        setSelection(snapshot.selection.start, snapshot.selection.end)
    }

    override fun replace(start: Int, endExclusive: Int, text: String) {
        beginBatchEdit()
        try {
            // A toolbar edit commits any composing region before changing its offsets.
            BaseInputConnection.removeComposingSpans(this.text)
            this.text.replace(start, endExclusive, text)
            setSelection(start + text.length)
        } finally {
            endBatchEdit()
        }
        requestFocus()
    }
}
