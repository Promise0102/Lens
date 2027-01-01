package com.doraemon.windsend.ui.rust

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.widget.EditText
import com.doraemon.windsend.platform.markAppWrite

internal open class TaggedEditor(context: Context) : EditText(context) {
    protected open val allowClipboard get() = true

    // Framework toolbar, accessibility and keyboard shortcuts converge
    // here. Tag the write before Android notifies the foreground watcher.
    override fun onTextContextMenuItem(id: Int): Boolean {
        if (id != android.R.id.cut && id != android.R.id.copy) return super.onTextContextMenuItem(id)
        val start = minOf(selectionStart, selectionEnd)
        val end = maxOf(selectionStart, selectionEnd)
        if (!allowClipboard || !isEnabled || start < 0 || end <= start || end > length()) return false
        val clipboard = context.getSystemService(ClipboardManager::class.java) ?: return false
        val clip = ClipData.newPlainText("", text.subSequence(start, end).toString())
        try {
            clip.markAppWrite()
            clipboard.setPrimaryClip(clip)
        } catch (_: Exception) {
            // Do not fall through to an unmarked platform copy or lose
            // the source selection if Android rejected an oversized cut.
            return true
        }
        if (id == android.R.id.cut) text.delete(start, end) else setSelection(end)
        return true
    }
}
