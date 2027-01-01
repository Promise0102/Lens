package com.doraemon.windsend.ui.history

import android.animation.ValueAnimator
import android.graphics.Typeface
import android.text.TextUtils
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat
import com.doraemon.windsend.R
import com.doraemon.windsend.history.HistoryContentType
import com.doraemon.windsend.history.HistoryDirection
import com.doraemon.windsend.history.HistoryFileItem
import com.doraemon.windsend.history.TransferHistoryEntry
import com.doraemon.windsend.transfer.TransferFormatting
import com.doraemon.windsend.ui.rust.EntryTree
import com.doraemon.windsend.ui.rust.FeedKind
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.RustUi
import java.text.NumberFormat
import java.util.Locale
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** Recycled card. One Android layout pass binds the native geometry, shaped
 * labels, accessible actions and a cancellable thumbnail request. */
internal class HistoryItemCard(private val feed: NativeFeed) : FrameLayout(feed.context) {
    private val res = feed.res
    private val card = feed.Surface(feed.paper, 1, 1f)
    private val art = feed.Art()
    private val image = ImageView(context).apply { scaleType = ImageView.ScaleType.CENTER_CROP }
    private val lead = FrameLayout(context)
    private val title = feed.text(5).apply {
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        ellipsize = TextUtils.TruncateAt.END
    }
    private val summary = feed.text(6, feed.muted).apply { maxLines = 1; ellipsize = TextUtils.TruncateAt.END }
    private val metadata = feed.text(7, feed.muted).apply { maxLines = 1; ellipsize = TextUtils.TruncateAt.END }
    private val disclosure = feed.Art()
    private val pin = feed.Art()
    private val more = feed.Art()
    private val preview = feed.text(8)
    private val snippet = feed.Surface(feed.surface, 18, .5f)
    private val children = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL }
    private var loader: Job? = null
    private var animation: ValueAnimator? = null
    private var owner: TransferHistoryEntry? = null
    private var pointerOwner: TransferHistoryEntry? = null

    init {
        val pad = feed.size(2)
        val side = feed.size(3)
        val inset = feed.size(10)
        card.setPadding(pad, pad, pad, pad)
        card.isFocusable = true
        lead.setBackgroundColor(feed.tile)
        lead.addView(art)
        lead.addView(image)
        val body = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            addView(title)
            addView(summary)
            addView(metadata)
            summary.setPadding(0, inset, 0, 0)
            metadata.setPadding(0, inset, 0, 0)
        }
        val end = LinearLayout(context).apply {
            gravity = Gravity.CENTER_VERTICAL
            addView(disclosure, feed.size(15), side)
            addView(pin, side, side)
            addView(more, side, side)
        }
        card.addView(feed.Line(FeedKind.History, lead, body, end))
        preview.ellipsize = TextUtils.TruncateAt.END
        val x = feed.size(12)
        val y = feed.size(13)
        preview.setPadding(x, y, x, y)
        snippet.addView(preview)
        card.addView(snippet, LinearLayout.LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT)
            .apply { topMargin = feed.size(11) })
        card.addView(children)
        addView(card, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT, Gravity.CENTER_HORIZONTAL))
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        card.layoutParams.width = minOf(MeasureSpec.getSize(widthMeasureSpec), feed.size(0))
        super.onMeasure(widthMeasureSpec, heightMeasureSpec)
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) pointerOwner = owner
        if (pointerOwner !== owner) {
            // ListView can reuse a holder while a refresh is being committed.
            // Never turn the release of the old press into a click on its successor.
            val cancel = MotionEvent.obtain(event)
            cancel.action = MotionEvent.ACTION_CANCEL
            super.dispatchTouchEvent(cancel)
            cancel.recycle()
            pointerOwner = null
            return true
        }
        if (event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL)
            pointerOwner = null
        return super.dispatchTouchEvent(event)
    }

    fun recycle() {
        animate().cancel()
        translationY = 0f
        cancelPendingInputEvents()
        owner = null
        loader?.cancel()
        loader = null
        animation?.cancel()
        animation = null
        image.setImageDrawable(null)
        preview.text = ""
        children.removeAllViews()
        card.setOnClickListener(null)
        card.setOnLongClickListener(null)
    }

    fun bind(entry: TransferHistoryEntry, tree: EntryTree, peer: String, list: HistoryList) {
        recycle()
        owner = entry
        fun live() = owner === entry && list.owns(entry)
        val payload = entry.filesPayload
        val head = payload.firstItem
        val batch = tree.disclosure
        val outgoing = entry.direction == HistoryDirection.OUTGOING
        val label = when (entry.contentType) {
            HistoryContentType.IMAGE -> head?.name ?: res.getString(R.string.history_type_image)
            HistoryContentType.FILE -> head?.name ?: res.getString(R.string.history_type_file)
            HistoryContentType.BATCH -> formatBatchSummary(res, payload)
            HistoryContentType.TEXT -> {
                val count = entry.textCharCount ?: entry.textPreview?.length ?: 0
                val text = res.getString(R.string.history_type_text)
                if (count <= 0) text else text + " · " + res.getQuantityString(R.plurals.history_char_count,
                    count, NumberFormat.getIntegerInstance().format(count))
            }
        }
        title.text = label
        title.maxLines = tree.titleLines
        metadata.text = formatHistoryTime(entry.createdAtEpochMs) + (if (outgoing) " · ↑ " else " · ↓ ") + peer
        summary.visibility = if (tree.summary) VISIBLE else GONE
        if (tree.summary) {
            val ext = head?.extension?.takeIf { entry.contentType == HistoryContentType.FILE && it.isNotEmpty() }
            summary.text = (ext?.let { it.uppercase(Locale.ROOT) + " · " } ?: "") +
                TransferFormatting.formatBytes(entry.dataSizeBytes)
        }
        snippet.visibility = if (tree.previewLines > 0) VISIBLE else GONE
        if (tree.previewLines > 0) {
            preview.maxLines = tree.previewLines
            preview.text = entry.textPreview.orEmpty().ifBlank { res.getString(R.string.history_empty_text) }
        }
        val glyph = when {
            entry.contentType == HistoryContentType.IMAGE -> "image"
            batch -> if (payload.imagesOnly) "image" else "folder"
            tree.previewLines > 0 -> "description"
            else -> fileGlyph(head)
        }
        art.bind(glyph, feed.accent, feed.px(tree.glyph.value.toInt()))
        val artwork = feed.px(tree.artwork.value.toInt())
        art.layoutParams = LayoutParams(artwork, artwork)
        image.layoutParams = LayoutParams(artwork, artwork)
        feed.clip(lead, artwork / 4f)
        image.visibility = GONE
        image.contentDescription = null
        val uri = head?.takeIf { entry.contentType == HistoryContentType.IMAGE && it.hasUsableUri }?.locationUri
        if (uri != null) loader = list.scope.launch {
            val bitmap = HistoryThumbnailLoader.loadThumbnail(context, uri) ?: return@launch
            if (live()) {
                image.setImageBitmap(bitmap.asAndroidBitmap())
                image.contentDescription = head.name
                image.visibility = VISIBLE
            }
        }
        disclosure.visibility = if (batch) VISIBLE else GONE
        disclosure.bind("expand_more", feed.muted)
        pin.bind(if (entry.isPinned) "push_pin" else "push_pin_outlined", if (entry.isPinned) feed.accent else feed.muted)
        pin.action(if (entry.isPinned) R.string.history_action_unpin else R.string.history_action_pin) {
            if (live()) list.actions.pin(entry)
        }
        more.bind("more", feed.muted)
        more.action(R.string.history_entry_actions) { if (live()) list.menu(entry, more) }

        fun details() { if (live()) list.interactions.openFromList(entry) }
        fun expand(open: Boolean, animate: Boolean) {
            if (open && children.childCount == 0) {
                for (file in payload.items.take(tree.filesShown)) {
                    val item = fileRow(file)
                    if (!file.isDirectory) item.setOnClickListener {
                        if (live() && entry.id in list.expanded) list.actions.file(entry, file)
                    }
                    children.addView(item)
                }
                if (tree.showAll) {
                    val total = payload.totalFileCount + payload.totalDirectoryCount
                    children.addView(feed.text(8, feed.accent).apply {
                        text = res.getQuantityString(R.plurals.history_action_view_all_items, total, total)
                        gravity = Gravity.END or Gravity.CENTER_VERTICAL
                        minimumHeight = feed.size(19)
                        isFocusable = true
                        setOnClickListener { details() }
                    })
                }
            }
            animation?.cancel()
            val params = children.layoutParams
            children.importantForAccessibility = if (open) IMPORTANT_FOR_ACCESSIBILITY_AUTO
                else IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            if (!animate || !ValueAnimator.areAnimatorsEnabled() || children.childCount == 0) {
                children.visibility = if (open) VISIBLE else GONE
                params.height = LayoutParams.WRAP_CONTENT
                children.layoutParams = params
                disclosure.rotation = if (open) 180f else 0f
                return
            }
            val start = if (children.visibility == GONE) 0 else children.height
            val w = (card.width - card.paddingLeft - card.paddingRight).coerceAtLeast(0)
            children.visibility = VISIBLE
            children.measure(MeasureSpec.makeMeasureSpec(w, MeasureSpec.EXACTLY),
                MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED))
            val extent = children.measuredHeight.coerceAtLeast(1)
            animation = ValueAnimator.ofInt(start, if (open) extent else 0).apply {
                duration = RustUi.motion(28, 0f, 0f, 0f).toLong()
                setInterpolator { RustUi.easing(it) }
                addUpdateListener {
                    val h = it.animatedValue as Int
                    disclosure.rotation = 180f * h / extent
                    params.height = if (open && h == extent) LayoutParams.WRAP_CONTENT else h
                    children.layoutParams = params
                    if (!open && h == 0) children.visibility = GONE
                }
                start()
            }
        }
        expand(batch && entry.id in list.expanded, false)
        card.setOnClickListener {
            if (!live()) return@setOnClickListener
            if (batch) {
                val open = list.expanded.add(entry.id)
                if (!open) list.expanded.remove(entry.id)
                expand(open, true)
            } else list.actions.primary(entry)
        }
        card.setOnLongClickListener { details(); true }
        ViewCompat.replaceAccessibilityAction(card, AccessibilityNodeInfoCompat.AccessibilityActionCompat.ACTION_LONG_CLICK,
            res.getString(R.string.history_action_details)) { _, _ -> details(); true }
    }

    private fun fileRow(item: HistoryFileItem) = LinearLayout(context).apply {
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = feed.size(19)
        isFocusable = !item.isDirectory
        val icon = feed.Art().apply { bind(fileGlyph(item), feed.accent, feed.size(16)) }
        val path = feed.text(6).apply {
            text = item.relativePath
            maxLines = 1
            ellipsize = TextUtils.TruncateAt.MIDDLE
        }
        val meta = feed.text(7, feed.muted).apply {
            text = if (item.isDirectory) res.getString(R.string.history_folder_label)
                else TransferFormatting.formatBytes(item.sizeBytes)
        }
        addView(icon, feed.size(14), feed.size(14))
        if (feed.spec[20] == 1) addView(LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            addView(path)
            addView(meta)
        }, LinearLayout.LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
        else {
            addView(path, LinearLayout.LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
            addView(meta)
        }
    }
}
