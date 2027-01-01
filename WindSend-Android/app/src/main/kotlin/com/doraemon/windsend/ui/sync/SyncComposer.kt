package com.doraemon.windsend.ui.sync

import android.graphics.Canvas
import android.os.Build
import android.text.InputType
import android.text.TextUtils
import android.view.Gravity
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import com.doraemon.windsend.ui.rust.TaggedEditor
import android.widget.LinearLayout
import androidx.core.view.SoftwareKeyboardControllerCompat
import androidx.core.widget.doAfterTextChanged
import com.doraemon.windsend.R
import com.doraemon.windsend.ui.rust.NativeFeed

/** Platform IME and clipboard bridge. The same Rust action mask is used for
 * touch, accessibility and keyboard send. Draft contents stay in Editable. */
internal class SyncComposer(
    private val feed: NativeFeed,
    private val selection: IntArray,
) : LinearLayout(feed.context) {
    private val plan = ComposerPlan(feed.res.configuration.screenWidthDp, feed.scale)
    private val frame = plan.frame
    private fun size(index: Int) = feed.px(frame[index])
    private val paste = feed.Art()
    private val send = feed.Art()
    private var editing = false
    private var running = false
    private var sending = false
    private var mask = -1
    private var change: ((String) -> Unit)? = null
    private var sendDraft: (() -> Unit)? = null
    private var sendClipboard: (() -> Unit)? = null
    private val field = object : TaggedEditor(context) {
        override val allowClipboard get() = editing
        init {
            background = null
            isSaveEnabled = false
            importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
            textLocales = feed.res.configuration.locales
            textSize = frame[8].toFloat()
            setTextColor(feed.ink)
            setHintTextColor(feed.muted)
            if (Build.VERSION.SDK_INT >= 29) textCursorDrawable?.mutate()?.setTint(feed.accent)
            hint = feed.res.getString(R.string.sync_input_placeholder)
            gravity = Gravity.START or Gravity.CENTER_VERTICAL
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE
            imeOptions = EditorInfo.IME_ACTION_SEND or EditorInfo.IME_FLAG_NO_EXTRACT_UI
            minLines = frame[9]
            maxLines = frame[10]
            minimumHeight = size(3)
            setPadding(size(6), size(7), size(6), size(7))
            setOnEditorActionListener { _, action, _ ->
                if (action != EditorInfo.IME_ACTION_SEND) false else {
                    if (send.isEnabled) send.performClick()
                    true
                }
            }
            doAfterTextChanged {
                if (editing) {
                    refresh(it?.isNotBlank() == true)
                    change?.invoke(it.toString())
                }
            }
        }

        override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection? {
            val input = super.onCreateInputConnection(outAttrs)
            outAttrs.imeOptions = outAttrs.imeOptions and EditorInfo.IME_FLAG_NO_ENTER_ACTION.inv()
            return input
        }

        override fun onSelectionChanged(start: Int, end: Int) {
            super.onSelectionChanged(start, end)
            if (editing && start >= 0 && end >= 0) {
                selection[0] = start
                selection[1] = end
            }
        }

        override fun onDraw(canvas: Canvas) {
            val saved = canvas.save()
            canvas.translate(scrollX.toFloat(), scrollY.toFloat())
            feed.painter.draw(canvas, this, feed.edge, 22, feed.notice, feed.accent,
                phase = frame[4].toFloat())
            canvas.restoreToCount(saved)
            super.onDraw(canvas)
        }
    }

    init {
        layoutDirection = feed.res.configuration.layoutDirection
        isFocusableInTouchMode = true
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        gravity = Gravity.BOTTOM
        setBackgroundColor(feed.surface)
        setPadding(size(0), size(1), size(0), size(1))
        val hit = size(3)
        paste.bind("content_paste", feed.accent, size(4))
        paste.action(R.string.sync_action_send_current_clipboard) { if (paste.isEnabled) sendClipboard?.invoke() }
        send.action(R.string.common_send) { if (send.isEnabled) sendDraft?.invoke() }
        addView(paste, hit, hit)
        addView(field, LayoutParams(0, WRAP_CONTENT, 1f).apply { marginStart = size(2); marginEnd = size(2) })
        addView(send, hit, hit)
    }

    fun bind(
        draft: String, active: Boolean, busy: Boolean,
        onChange: (String) -> Unit, onClipboard: () -> Unit, onDraft: () -> Unit,
    ) {
        change = onChange
        sendClipboard = onClipboard
        sendDraft = onDraft
        running = active
        sending = busy
        if (!active) blur()
        // Never assign an identical value. Replacing Editable would discard
        // the composing region, cursor, spans and undo history on every key.
        if (!editing || !TextUtils.equals(field.text, draft)) {
            editing = false
            field.setText(draft)
            val start = selectionOffset(selection[0], draft.length)
            val end = selectionOffset(selection[1], draft.length)
            selection[0] = start
            selection[1] = end
            editing = true
            field.setSelection(start, end)
        }
        refresh(draft.isNotBlank())
    }

    private fun refresh(nonBlank: Boolean) {
        val flags = plan.commands(running, sending, nonBlank)
        if (mask == flags) return
        mask = flags
        val enabled = flags and 1 != 0
        if (field.isEnabled != enabled) field.isEnabled = enabled
        paste.isEnabled = field.isEnabled
        paste.alpha = if (paste.isEnabled) 1f else .38f
        send.isEnabled = flags and 2 != 0
        send.disc = if (send.isEnabled) feed.accent else feed.notice
        send.bind("send", if (send.isEnabled) feed.onAccent else feed.muted, size(5))
    }

    fun blur() {
        if (field.isFocused) {
            SoftwareKeyboardControllerCompat(field).hide()
            field.clearFocus()
            requestFocus()
        }
    }

    fun release() {
        blur()
        editing = false
        change = null
        sendClipboard = null
        sendDraft = null
    }
}
