package com.doraemon.windsend.ui.sync

import android.animation.ValueAnimator
import android.graphics.Canvas
import android.graphics.Path
import android.graphics.Typeface
import android.text.TextUtils
import android.view.Gravity
import android.view.MotionEvent
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.Space
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.core.view.ViewCompat
import androidx.core.view.accessibility.AccessibilityNodeInfoCompat.AccessibilityActionCompat
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.sync.ClipboardPayload
import com.doraemon.windsend.sync.CatchUpReceipt
import com.doraemon.windsend.sync.RemoteClipboardApplyOutcome
import com.doraemon.windsend.sync.SyncEventOrigin
import com.doraemon.windsend.ui.rust.FeedKind
import com.doraemon.windsend.ui.rust.RustUi
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** Binding for a single native event node. Left/right profiles have separate
 * recycled types. The viewport retains no image cache or clipboard copies. */
internal class SyncBubble(private val list: SyncList, private val outgoing: Boolean) :
    LinearLayout(list.context) {
    private val feed = list.feed
    private val res = feed.res
    private val tint = if (outgoing) feed.onOutgoing else feed.ink
    private val fill = if (outgoing) feed.outgoing else feed.incoming
    private var target: SyncTarget? = null
    private var lastPlan: TimelineScene.Bubble? = null
    private var pressedOn: SyncTarget? = null
    private var loader: Job? = null
    private val avatar = FrameLayout(context).apply {
        val side = feed.size(39)
        val art = feed.Art(if (outgoing) feed.phone else feed.secondary)
        if (outgoing) art.bind("smartphone", feed.accent, feed.size(34))
        else art.bind("computer", feed.onSecondary, feed.size(34))
        addView(art, side, side)
    }
    private val clipping = Path()
    private val corners = FloatArray(8)
    private val body = object : LinearLayout(context) {
        init {
            orientation = VERTICAL
            setPadding(feed.size(23), feed.size(24), feed.size(23), feed.size(24))
            isFocusable = true
            setWillNotDraw(false)
        }
        override fun draw(canvas: Canvas) {
            // The asymmetric corners clip images, text and press feedback together.
            clipping.rewind()
            clipping.addRoundRect(0f, 0f, width.toFloat(), height.toFloat(), corners, Path.Direction.CW)
            val saved = canvas.save()
            canvas.clipPath(clipping)
            super.draw(canvas)
            canvas.restoreToCount(saved)
        }
        override fun onDraw(canvas: Canvas) {
            feed.painter.draw(canvas, this, feed.edge, 22, fill, tint)
        }
        override fun dispatchTouchEvent(event: MotionEvent): Boolean {
            if (event.actionMasked == MotionEvent.ACTION_DOWN) pressedOn = target
            if (pressedOn !== target) return false
            return super.dispatchTouchEvent(event)
        }
    }
    private val line = feed.Line(if (outgoing) FeedKind.Outgoing else FeedKind.Incoming,
        if (outgoing) Space(context) else avatar, body, if (outgoing) avatar else Space(context))
    private val preview = feed.text(25, tint).apply { ellipsize = TextUtils.TruncateAt.END }
    private val disclosure = feed.text(6, feed.accent).apply {
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
        setPadding(0, feed.size(26), 0, 0)
    }
    private val media = FrameLayout(context).apply {
        feed.clip(this, feed.size(18).toFloat())
        setBackgroundColor(feed.notice)
    }
    private val picture = ImageView(context).apply {
        scaleType = ImageView.ScaleType.CENTER_CROP
        contentDescription = res.getString(R.string.history_type_image)
        adjustViewBounds = true
        minimumHeight = feed.size(30)
        maxHeight = feed.size(31)
    }
    private val note = feed.text(7)
    private val labels = LinearLayout(context).apply {
        orientation = if (feed.spec[20] == 1) VERTICAL else HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL or if (outgoing) Gravity.END else Gravity.START
    }

    init {
        orientation = VERTICAL
        gravity = if (outgoing) Gravity.END else Gravity.START
        setPadding(feed.size(37), feed.size(10), feed.size(37), feed.size(10))
        addView(line, MATCH_PARENT, WRAP_CONTENT)
        addView(note, WRAP_CONTENT, WRAP_CONTENT)
        addView(labels, WRAP_CONTENT, WRAP_CONTENT)
    }

    fun recycle() {
        loader?.cancel()
        loader = null
        target = null
        lastPlan = null
        body.cancelPendingInputEvents()
        body.cancelLongPress()
        body.isPressed = false
        body.setOnLongClickListener(null)
        body.setOnClickListener(null)
        ViewCompat.removeAccessibilityAction(body, AccessibilityActionCompat.ACTION_LONG_CLICK.id)
        preview.animate().cancel()
        preview.alpha = 1f
        preview.text = ""
        picture.setImageDrawable(null)
        media.removeAllViews()
        body.removeAllViews()
        note.text = ""
        labels.removeAllViews()
    }

    fun bind(next: SyncTarget, node: TimelineScene.Bubble) {
        // An acknowledgement can update one caption while the same PNG
        // is still decoding. Keep its loader, press state and focus intact.
        val previous = target
        if (lastPlan != null && previous != null && previous.item === next.item && list.owns(previous)) {
            if (lastPlan?.receipt != node.receipt) {
                labels.removeAllViews()
                bindCaption(next, node)
            }
            lastPlan = node
            return
        }
        recycle()
        target = next
        lastPlan = node
        val item = next.item
        val plan = node.layout
        val top = feed.size(27).toFloat()
        corners.fill(top, 0, 4)
        corners.fill(feed.px(plan[if (feed.rtl) 2 else 3]).toFloat(), 4, 6)
        corners.fill(feed.px(plan[if (feed.rtl) 3 else 2]).toFloat(), 6, 8)
        line.limit = plan[6]
        fun fold(open: Boolean) {
            preview.maxLines = if (open) node.expandedLines else plan[1]
            disclosure.text = res.getString(if (open) R.string.sync_show_less else R.string.sync_read_more)
        }
        if (item.isImage) {
            bindImage(next)
        } else {
            preview.text = item.previewPlainText
            body.addView(preview, WRAP_CONTENT, WRAP_CONTENT)
            fold(item.id in list.expanded)
            if (plan[0] == 2) body.addView(disclosure, WRAP_CONTENT, WRAP_CONTENT)
        }
        if (plan[0] != 0) body.setOnClickListener {
            if (target !== next || !list.owns(next)) return@setOnClickListener
            when (plan[0]) {
                1 -> list.preview(next)
                2 -> {
                    if (!list.expanded.add(item.id)) list.expanded.remove(item.id)
                    fold(item.id in list.expanded)
                    if (ValueAnimator.areAnimatorsEnabled()) {
                        preview.alpha = .6f
                        preview.animate().alpha(1f).setInterpolator { RustUi.easing(it) }
                            .setDuration(RustUi.motion(28, 0f, 0f, 0f).toLong()).start()
                    }
                }
            }
        }
        body.isClickable = plan[0] != 0
        fun open() { if (target === next) list.open(next, node.actions) }
        body.setOnLongClickListener { open(); true }
        ViewCompat.replaceAccessibilityAction(body, AccessibilityActionCompat.ACTION_LONG_CLICK,
            res.getString(R.string.history_entry_actions)) { _, _ -> open(); true }
        bindCaption(next, node)
    }

    private fun bindImage(next: SyncTarget) {
        fun unavailable() {
            media.removeAllViews()
            val row = LinearLayout(context).apply {
                gravity = Gravity.CENTER_VERTICAL
                setPadding(feed.size(11), feed.size(11), feed.size(11), feed.size(11))
                val side = feed.size(4)
                addView(feed.Art().apply { bind("image", tint, side) }, side, side)
                addView(feed.text(6, tint).apply {
                    text = res.getString(R.string.sync_image_evicted_hint)
                    setPaddingRelative(feed.size(11), 0, 0, 0)
                }, WRAP_CONTENT, WRAP_CONTENT)
            }
            media.addView(row, MATCH_PARENT, WRAP_CONTENT)
        }
        body.addView(media, MATCH_PARENT, WRAP_CONTENT)
        val image = next.item.payload as? ClipboardPayload.ImagePng
        if (image == null) unavailable() else {
            media.addView(feed.Spinner(), MATCH_PARENT, feed.size(32))
            loader = list.scope.launch {
                val bitmap = decodeSyncImageBitmap(image.bytes, feed.spec[33])
                if (next !== target) return@launch
                if (!list.owns(next)) {
                    // An outgoing animation can reverse before detachment.
                    // Rebind the placeholder when that page becomes active.
                    lastPlan = null
                    return@launch
                }
                if (bitmap == null) unavailable() else {
                    picture.setImageBitmap(bitmap.asAndroidBitmap())
                    media.removeAllViews()
                    media.addView(picture, MATCH_PARENT, WRAP_CONTENT)
                }
            }
        }
        body.addView(feed.text(7, tint).apply {
            text = ClipboardSyncFormatting.formatImageSizeKb(res, next.item.byteSize)
            setPadding(0, feed.size(26), 0, 0)
        }, WRAP_CONTENT, WRAP_CONTENT)
    }

    private fun bindCaption(next: SyncTarget, node: TimelineScene.Bubble) {
        val item = next.item
        val plan = node.layout
        val start = feed.px(plan[4])
        val end = feed.px(plan[5])
        note.visibility = if (plan[7] == 0) GONE else VISIBLE
        if (plan[7] != 0) {
            val failure = (item.origin as? SyncEventOrigin.Remote)?.outcome as? RemoteClipboardApplyOutcome.Failed
            note.setPaddingRelative(start, feed.size(21), end, 0)
            note.setTextColor(if (failure == null) feed.muted else feed.error)
            note.text = if (failure == null) res.getString(R.string.sync_clipboard_unchanged)
                else failure.message?.takeIf { it.isNotBlank() } ?: res.getString(R.string.sync_apply_failed)
        }
        labels.setPaddingRelative(start, feed.size(21), end, 0)
        for (i in 8..plan.lastIndex) when (plan[i]) {
            0 -> {
                val (glyph, label, color) = when (checkNotNull(node.receipt)) {
                    CatchUpReceipt.PENDING -> Triple("sync", R.string.sync_catch_up_pending, feed.muted)
                    CatchUpReceipt.CONFIRMED -> Triple("check", R.string.sync_catch_up_confirmed, feed.accent)
                    CatchUpReceipt.UNCONFIRMED -> Triple("warning", R.string.sync_catch_up_unconfirmed, feed.error)
                }
                val badge = LinearLayout(context).apply {
                    accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
                    gravity = Gravity.CENTER_VERTICAL
                    val size = feed.size(34)
                    addView(feed.Art().apply { bind(glyph, color, size) }, size, size)
                    addView(feed.text(6, color).apply {
                        text = res.getString(label)
                        setPaddingRelative(feed.size(10), 0, feed.size(35), 0)
                    }, WRAP_CONTENT, WRAP_CONTENT)
                }
                labels.addView(badge, LayoutParams(WRAP_CONTENT, WRAP_CONTENT,
                    if (labels.orientation == HORIZONTAL) 1f else 0f))
            }
            1, 2 -> labels.addView(feed.text(7, feed.muted).apply {
                text = buildString {
                    append(ClipboardSyncFormatting.formatClockTime(res, item.createdAtEpochMs))
                    if (plan[i] == 2) append(" · " + ClipboardSyncFormatting.formatSourceLabel(res, item.origin))
                    append(" · #" + item.eventId)
                }
            }, WRAP_CONTENT, WRAP_CONTENT)
            3 -> {
                val size = feed.size(28)
                val icon = feed.Art().apply { bind("code", feed.muted, size) }
                labels.addView(icon, LayoutParams(size, size).apply { marginStart = feed.size(35) })
            }
        }
    }
}
