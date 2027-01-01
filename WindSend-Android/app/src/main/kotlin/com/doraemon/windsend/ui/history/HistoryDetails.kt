package com.doraemon.windsend.ui.history

import android.graphics.Bitmap
import android.graphics.Typeface
import android.text.Selection
import android.text.Spannable
import android.view.ActionMode
import android.view.Menu
import android.view.MenuItem
import android.view.View
import android.view.ViewGroup
import android.widget.BaseAdapter
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.ListView
import android.widget.TextView
import com.doraemon.windsend.R
import com.doraemon.windsend.history.HistoryContentType
import com.doraemon.windsend.history.HistoryDirection
import com.doraemon.windsend.history.HistoryFileItem
import com.doraemon.windsend.history.HistoryTextContent
import com.doraemon.windsend.history.HistoryUriAccess
import com.doraemon.windsend.history.TransferHistoryEntry
import com.doraemon.windsend.transfer.TransferFormatting
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.PanelView
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.copyTaggedRange
import com.doraemon.windsend.ui.rust.render
import java.text.NumberFormat

/** One native viewport for an immutable body. A pin update or an overlaid
 * confirmation keeps the visible block, selection and scroll position. */
internal class HistoryDetails(
    private val feed: NativeFeed,
    entry: TransferHistoryEntry,
    content: HistoryTextContent?,
    private val active: () -> Boolean,
) : ListView(feed.context) {
    private val res = feed.res
    private val style = feed.style
    private val header = PanelView(context)
    private val peer = PanelView(context)
    private val trace = PanelView(context)
    private val commands = PanelView(context)
    private val payload = entry.filesPayload
    private val readable = content as? HistoryTextContent.Readable
    private val blocks = readable?.let { HistoryTextBlocks(it.text) }
    private val image = if (entry.contentType == HistoryContentType.IMAGE) payload.firstItem else null
    private var art: View? = null
    private var picture: ImageView? = null
    private var traceLabel = ""
    private var peerLabel = 0
    private var peerGlyph = ""
    private lateinit var openFile: (HistoryFileItem) -> Unit
    private lateinit var copyBody: (HistoryTextContent.Readable) -> Unit
    private lateinit var preview: () -> Unit

    private val plan = RustUi.page(75, intArrayOf(entry.contentType.dbValue, when (content) {
        null -> 0
        is HistoryTextContent.Complete -> 1
        is HistoryTextContent.Partial -> 2
        HistoryTextContent.Unavailable -> 3
    }, (entry.textPreview != null).bit(), blocks?.count ?: 0, readable?.text?.length ?: 0,
        payload.items.size, payload.omittedItemCount, (image?.hasUsableUri == true).bit(),
        (image?.uriAccess != HistoryUriAccess.PERSISTENT).bit(), feed.scale))

    private fun head(view: View) = addHeaderView(view, null, false)
    private fun summary(title: String, detail: String = "", status: String = "", error: Boolean = false) =
        PanelView(context).also { it.render(style, "summary", title, detail, status, error = error) }

    fun bind(
        entry: TransferHistoryEntry, peerName: String, bitmap: Bitmap?, actions: List<UiAction>,
        onFile: (HistoryFileItem) -> Unit, onCopy: (HistoryTextContent.Readable) -> Unit,
        onPreview: () -> Unit, onPin: () -> Unit, onDismiss: () -> Unit, onTrace: ((String) -> Unit)?,
    ) {
        openFile = onFile
        copyBody = onCopy
        preview = onPreview
        val (glyph, label) = when (entry.contentType) {
            HistoryContentType.TEXT -> "description" to R.string.history_type_text
            HistoryContentType.FILE -> "file_present" to R.string.history_type_file
            HistoryContentType.IMAGE -> "image" to R.string.history_type_image
            HistoryContentType.BATCH -> "folder" to R.string.history_type_batch
        }
        header.render(style, "draft_head", res.getString(label), formatHistoryFullTimestamp(res, entry.createdAtEpochMs),
            glyph = glyph, actions = listOf(
                UiAction("close", res.getString(R.string.common_close), tap = onDismiss),
                UiAction(if (entry.isPinned) "push_pin" else "push_pin_outlined",
                    res.getString(if (entry.isPinned) R.string.history_action_unpin else R.string.history_action_pin),
                    tap = onPin),
            ))
        peer.render(style, "row", res.getString(peerLabel), peerName, glyph = peerGlyph)
        if (traceLabel.isNotEmpty()) {
            trace.visibility = if (onTrace != null) VISIBLE else GONE
            trace.render(style, "row", traceLabel, glyph = "bug_report",
                actions = listOf(UiAction("main", enabled = onTrace != null) {
                    if (active()) onTrace?.invoke(checkNotNull(entry.diagnosticOpId))
                }))
        }
        commands.render(style, "actions", actions = actions)
        picture?.setImageBitmap(bitmap)
        art?.visibility = if (bitmap == null) VISIBLE else INVISIBLE
    }

    init {
        isNestedScrollingEnabled = true
        setItemsCanFocus(true)
        divider = null
        setPadding(feed.size(12), 0, feed.size(12), feed.size(2))
        head(header)
        val count = entry.textCharCount
        val op = entry.diagnosticOpId
        val meta = RustUi.page(33, intArrayOf((entry.direction == HistoryDirection.OUTGOING).bit(),
            (entry.contentType == HistoryContentType.TEXT).bit(), (count != null).bit(), (!op.isNullOrBlank()).bit()))
        for (row in meta) when (row) {
            0, 1 -> {
                peerLabel = if (row == 0) R.string.history_detail_sent_to else R.string.history_detail_received_from
                peerGlyph = if (row == 0) "arrow_upward" else "arrow_downward"
                head(peer)
            }
            2, 3 -> {
                val size = TransferFormatting.formatBytes(entry.dataSizeBytes)
                val value = if (row == 2 && count != null) {
                    val chars = NumberFormat.getIntegerInstance().format(count)
                    size + " · " + res.getQuantityString(R.plurals.history_char_count, count, chars)
                } else size
                head(PanelView(context).apply {
                    render(style, "row", res.getString(R.string.history_detail_size), value, glyph = "storage")
                })
            }
            4 -> {
                traceLabel = res.getString(R.string.history_detail_trace_op, op)
                head(trace)
            }
        }
        if (plan[2] != 0) head(commands)
        head(feed.text(8, feed.muted, heading = true).apply {
            text = res.getString(R.string.history_detail_content)
            setPadding(0, feed.size(11), 0, feed.size(11))
        })
        for (index in 4 until plan.size) when (val row = plan[index]) {
            0 -> {
                head(feed.Spinner())
                head(summary(res.getString(R.string.history_detail_loading)))
            }
            1 -> head(feed.text(6).apply {
                typeface = Typeface.MONOSPACE
                text = entry.textPreview
            })
            2 -> head(summary(res.getString(R.string.history_text_partial_detail), error = true))
            3 -> head(summary(res.getString(R.string.history_text_unavailable), error = true))
            4, 5 -> head(FrameLayout(context).apply {
                val height = feed.px(plan[3])
                setBackgroundColor(feed.surface)
                feed.clip(this, feed.size(18).toFloat())
                art = feed.Art().also {
                    it.bind("image", feed.muted, feed.size(3))
                    addView(it, ViewGroup.LayoutParams.MATCH_PARENT, height)
                }
                picture = ImageView(context).also {
                    it.scaleType = ImageView.ScaleType.FIT_CENTER
                    addView(it, LayoutParams.MATCH_PARENT, height)
                }
                contentDescription = image?.name ?: res.getString(R.string.history_type_image)
                if (row == 4) {
                    isFocusable = true
                    setOnClickListener { if (active()) preview() }
                }
            })
            6, 7 -> checkNotNull(image).let {
                head(summary(it.name, TransferFormatting.formatBytes(it.sizeBytes),
                    if (row == 7) res.getString(R.string.history_source_expired_badge) else ""))
            }
            8 -> addFooterView(summary(res.getQuantityString(R.plurals.history_omitted_items_notice,
                payload.omittedItemCount, payload.omittedItemCount)), null, false)
        }
        if (plan[2] == 0) addFooterView(commands, null, false)
        adapter = object : BaseAdapter() {
            override fun getCount() = plan[1]
            override fun getItem(position: Int) = position
            override fun getItemId(position: Int) = position.toLong()
            override fun hasStableIds() = true
            override fun getView(position: Int, recycled: View?, parent: ViewGroup): View {
                if (plan[0] == 1) return (recycled as? SelectionBlock ?: SelectionBlock()).apply {
                    if (tag != position) {
                        clearFocus()
                        tag = position
                        text = checkNotNull(blocks)[position]
                    }
                }
                val file = payload.items[position]
                return (recycled as? PanelView ?: PanelView(context)).apply {
                    owner(position.toLong())
                    val label = if (file.isDirectory) res.getString(R.string.history_folder_label)
                        else TransferFormatting.formatBytes(file.sizeBytes) +
                            if (file.uriAccess != HistoryUriAccess.PERSISTENT)
                                " · " + res.getString(R.string.history_source_expired_badge) else ""
                    render(style, "row", file.relativePath, label, glyph = fileGlyph(file),
                        actions = if (file.isDirectory) emptyList() else listOf(UiAction("main") {
                            if (active() && tag == position.toLong()) openFile(file)
                        }))
                }
            }
        }
    }

    // Select all on a virtualized block must never silently copy a prefix.
    // Range-copy goes through the same app-write tagging as native editors.
    private inner class SelectionBlock : TextView(feed.context), ActionMode.Callback {
        private val virtual = plan[1] > 1
        private var whole = false
        init {
            setTextIsSelectable(true)
            textLocales = res.configuration.locales
            typeface = Typeface.MONOSPACE
            textSize = feed.spec[6].toFloat()
            setTextColor(feed.ink)
            if (virtual) customSelectionActionModeCallback = this
        }
        override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean {
            menu.removeItem(android.R.id.selectAll)
            menu.add(Menu.NONE, COPY_BODY, Menu.NONE, if (readable is HistoryTextContent.Partial)
                R.string.history_action_copy_partial else R.string.history_action_copy_all)
            return true
        }
        override fun onPrepareActionMode(mode: ActionMode, menu: Menu): Boolean {
            menu.removeItem(android.R.id.selectAll)
            return false
        }
        override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean {
            if (item.itemId != COPY_BODY) return false
            mode.finish()
            if (active()) copyBody(checkNotNull(readable))
            return true
        }
        override fun onDestroyActionMode(mode: ActionMode) { whole = false }
        override fun onSelectionChanged(start: Int, end: Int) {
            super.onSelectionChanged(start, end)
            whole = false
        }
        override fun onTextContextMenuItem(id: Int): Boolean {
            if (!active()) return false
            if (virtual && id == android.R.id.selectAll) {
                // Ctrl+A marks the document, it must not write to the
                // clipboard before the user actually chooses Copy.
                Selection.setSelection(text as Spannable, 0, length())
                whole = true
                return true
            }
            if (id != android.R.id.copy) return super.onTextContextMenuItem(id)
            if (whole) {
                whole = false
                copyBody(checkNotNull(readable))
                return true
            }
            val start = minOf(selectionStart, selectionEnd)
            val end = maxOf(selectionStart, selectionEnd)
            if (start >= 0 && end > start && end <= length() && context.copyTaggedRange(text, start, end))
                Selection.setSelection(text as Spannable, end)
            return true
        }
    }
    private companion object { const val COPY_BODY = 0x1a0e51 }
}
