package com.doraemon.windsend.ui.sync

import android.animation.ValueAnimator
import android.graphics.drawable.ColorDrawable
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.AbsListView
import android.widget.BaseAdapter
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.PopupWindow
import androidx.core.view.doOnLayout
import com.doraemon.windsend.R
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.sync.ClipboardSyncTimelineItem
import com.doraemon.windsend.sync.ClipboardSyncTimelineItem.EventItem
import com.doraemon.windsend.sync.ClipboardSyncTimelineItem.StatusItem
import com.doraemon.windsend.sync.ClipboardSyncUiState
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.OverlayContent
import com.doraemon.windsend.ui.rust.RustOverlayWindow
import com.doraemon.windsend.ui.rust.RustUi
import kotlinx.coroutines.CoroutineScope

internal class SyncActions(
    val current: () -> ClipboardSyncUiState,
    val diagnostic: (String) -> Unit,
    val reconnect: () -> Unit,
    val send: () -> Unit,
    val preview: (SyncTarget) -> Unit,
    val copy: (EventItem) -> Unit,
    val save: (EventItem) -> Unit,
    val delete: (EventItem) -> Unit,
)

/** Android owns recycling, shaped labels, focus and IME resizing. Rust emits
 * all timeline slots including status-only pages, recovery controls and menus. */
internal class SyncList(
    val feed: NativeFeed,
    val scope: CoroutineScope,
    private val viewport: SyncViewport,
) : ListView(feed.context) {
    private val res = feed.res
    private var order = IntArray(2)
    private lateinit var settings: AppUiSettings
    private lateinit var scene: TimelineScene
    private lateinit var state: ClipboardSyncUiState
    private lateinit var actions: SyncActions
    private var active = false
    private var popup: PopupWindow? = null
    private var menu: SyncTarget? = null
    private var serial = 0L
    private val keys = mutableMapOf<String, Long>()
    val expanded = mutableSetOf<String>()
    private val rows = object : BaseAdapter() {
        override fun getCount() = order.size - 2
        override fun hasStableIds() = true
        override fun getItem(position: Int): ClipboardSyncTimelineItem? {
            val row = order[position + 2]
            return if (row < 0) null else state.timeline[scene.rows[row].index]
        }
        override fun getItemId(position: Int): Long {
            val item = getItem(position) ?: return order[position + 2].toLong()
            return keys.getOrPut(item.id) { ++serial }
        }
        override fun getViewTypeCount() = 5
        override fun getItemViewType(position: Int): Int = when (val item = getItem(position)) {
            null -> if (position == 0) 0 else 1
            is StatusItem -> 2
            is EventItem -> if (item.isOutgoing) 4 else 3
        }
        override fun getView(position: Int, recycled: View?, parent: ViewGroup): View {
            return when (val item = getItem(position)) {
                null -> if (position == 0) banner() else emptyState()
                is StatusItem -> notice(item)
                is EventItem -> (recycled as? SyncBubble ?: SyncBubble(this@SyncList, item.isOutgoing)).apply {
                    bind(SyncTarget(state, item), checkNotNull(scene.rows[order[position + 2]].bubble))
                }
            }
        }
    }

    init {
        layoutDirection = res.configuration.layoutDirection
        setItemsCanFocus(true)
        divider = null
        isSaveEnabled = false
        adapter = rows
        setRecyclerListener { (it as? SyncBubble)?.recycle() }
        setOnScrollListener(object : AbsListView.OnScrollListener {
            override fun onScrollStateChanged(view: AbsListView, scrollState: Int) = Unit
            override fun onScroll(view: AbsListView, first: Int, count: Int, total: Int) {
                if (!active || count == 0 || total == 0) return
                viewport.first = first
                viewport.top = (view.getChildAt(0)?.top ?: view.paddingTop) - view.paddingTop
                viewport.distance = (total - first - count).coerceAtLeast(0)
                viewport.idle = !isStackFromBottom
            }
        })
    }

    fun bind(
        model: ClipboardSyncUiState, layout: TimelineScene, config: AppUiSettings,
        visible: Boolean, callbacks: SyncActions,
    ) {
        val initial = !::state.isInitialized
        val changed = initial || scene !== layout || state.timeline !== model.timeline ||
            state.deviceName != model.deviceName || state.lastDiagnosticOpId != model.lastDiagnosticOpId ||
            state.sessionId != model.sessionId || visible != active
        active = visible
        settings = config
        actions = callbacks
        if (menu?.available(model, active) == false) popup?.dismiss()
        if (!changed) return
        importantForAccessibility = if (active) IMPORTANT_FOR_ACCESSIBILITY_AUTO
            else IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        val arrived = initial || model.timeline.lastOrNull()?.id != state.timeline.lastOrNull()?.id
        val previous = viewport.first
        val top = viewport.top
        val plan = layout.transcript(viewport, initial, arrived)
        if (!initial && (model.sessionId != state.sessionId || model.deviceId != state.deviceId)) {
            keys.clear()
            expanded.clear()
        }
        if (initial || state.timeline !== model.timeline) {
            val present = model.timeline.mapTo(HashSet()) { it.id }
            keys.keys.retainAll(present)
            expanded.retainAll(present)
        }
        state = model
        scene = layout
        order = plan
        isStackFromBottom = plan[0] != 0
        transcriptMode = if (isStackFromBottom) TRANSCRIPT_MODE_NORMAL else TRANSCRIPT_MODE_DISABLED
        setPadding(0, feed.px(layout.top.value.toInt()), 0,
            if (isStackFromBottom) feed.px(layout.bottom.value.toInt()) else feed.size(29))
        rows.notifyDataSetChanged()
        when (plan[1]) {
            1 -> setSelectionFromTop(previous.coerceIn(0, rows.count - 1), top)
            2 -> if (!initial) setSelection(rows.count - 1)
            3 -> doOnLayout {
                if (active && order === plan && canScrollVertically(1)) {
                    if (ValueAnimator.areAnimatorsEnabled()) smoothScrollToPosition(rows.count - 1)
                    else setSelection(rows.count - 1)
                }
            }
        }
    }

    fun owns(target: SyncTarget) = target.available(actions.current(), active)
    fun preview(target: SyncTarget) { if (owns(target)) actions.preview(target) }
    fun open(target: SyncTarget, commands: IntArray) {
        if (!isAttachedToWindow || !owns(target)) return
        popup?.dismiss()
        val panel = RustOverlayWindow(context, sheet = true)
        panel.theme(settings)
        val window = PopupWindow(panel, MATCH_PARENT, MATCH_PARENT, true)
        popup = window
        menu = target
        window.setBackgroundDrawable(ColorDrawable(0x35000000))
        window.setOnDismissListener {
            if (popup === window) {
                popup = null
                menu = null
            }
        }
        panel.isCurrent = { it === menu && owns(target) }
        panel.bind(target, RustUi.page(69, commands), window::dismiss) { role, _ ->
            val label = when (role) {
                0 -> R.string.sync_action_copy_to_clipboard
                1 -> R.string.sync_action_save_image
                2 -> R.string.sync_action_delete_bubble
                else -> return@bind OverlayContent()
            }
            OverlayContent(res.getString(label)) {
                if (target === menu && owns(target)) when (role) {
                    0 -> actions.copy(target.item)
                    1 -> actions.save(target.item)
                    2 -> actions.delete(target.item)
                }
                window.dismiss()
            }
        }
        window.showAtLocation(this, Gravity.BOTTOM, 0, 0)
    }

    private fun wrap(view: View, margin: Int, gap: Int, wide: Boolean = false) =
        FrameLayout(context).apply {
            setPadding(feed.size(margin), feed.size(gap), feed.size(margin), feed.size(gap))
            addView(view, FrameLayout.LayoutParams(if (wide) MATCH_PARENT else WRAP_CONTENT,
                WRAP_CONTENT, Gravity.CENTER))
        }

    private fun title(label: String, tint: Int, style: Int, heading: Boolean) =
        LinearLayout(context).apply {
            gravity = Gravity.CENTER_VERTICAL
            val side = feed.size(34)
            addView(feed.Art().apply { bind("info", tint, side) }, side, side)
            addView(feed.text(style, tint, heading).apply {
                text = label
                setPaddingRelative(feed.size(26), 0, 0, 0)
            }, WRAP_CONTENT, WRAP_CONTENT)
        }

    private fun banner(): View {
        val model = state
        val header = scene.header
        val paused = header[2] != 0
        val body = feed.Surface(feed.banner, 1).apply {
            setPadding(feed.size(23), feed.size(24), feed.size(23), feed.size(24))
            val label = if (paused) R.string.sync_notice_paused else R.string.sync_mode_foreground_title
            addView(title(res.getString(label), feed.onSecondary, 8, true))
            if (header[4] != 0) addView(feed.text(7, feed.onSecondary).apply {
                text = res.getString(R.string.sync_ack_badge, model.outboundAckUpTo)
            })
            if (header[5] != 0) addView(feed.text(7, feed.accent).apply {
                val count = model.pendingOutboundCount
                text = res.getQuantityString(R.plurals.sync_pending_badge, count, count)
            })
            addView(feed.text(6, feed.onSecondary).apply {
                text = res.getString(if (paused) R.string.sync_paused_body else R.string.sync_mode_foreground_body)
                setPadding(0, feed.size(10), 0, 0)
            })
            for (role in header.drop(6)) addView(feed.Action(
                if (role == 0) R.string.feedback_action_diagnostics else R.string.sync_action_reconnect,
                role == 1,
            ) {
                if (active && state === model) {
                    if (role == 0) actions.diagnostic(model.lastDiagnosticOpId ?: model.sessionId)
                    else actions.reconnect()
                }
            })
        }
        return wrap(body, 2, 26, true)
    }

    private fun notice(item: StatusItem): View {
        val text = ClipboardSyncFormatting.formatStatusNotice(res, item, state.deviceName)
        val body = feed.Surface(feed.notice, 1).apply {
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(feed.size(12), feed.size(26), feed.size(12), feed.size(26))
            addView(title(text, feed.muted, 6, false))
            val id = item.diagnosticOpId
            if (!id.isNullOrBlank()) addView(feed.Action(R.string.feedback_action_diagnostics, false) {
                if (active && actions.current().timeline.any { it === item }) actions.diagnostic(id)
            })
        }
        return wrap(body, 4, 26)
    }

    private fun emptyState(): View {
        val body = LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            val side = feed.size(3)
            addView(feed.Art().apply { bind("sync_alt", feed.accent, side) }, side, side)
            addView(feed.text(5, heading = true).apply { text = res.getString(R.string.sync_empty_title) })
            addView(feed.text(8, feed.muted).apply {
                text = res.getString(R.string.sync_empty_body)
                gravity = Gravity.CENTER
                setPadding(0, feed.size(11), 0, feed.size(11))
            })
            addView(feed.Action(R.string.sync_action_send_current_clipboard, true) {
                if (active && actions.current().isRunning) actions.send()
            }.apply {
                isEnabled = active && state.isRunning
                alpha = if (isEnabled) 1f else 0.4f
            })
        }
        return wrap(body, 29, 4, true)
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean = !active || super.dispatchTouchEvent(event)
    override fun onDetachedFromWindow() {
        popup?.dismiss()
        for (index in 0 until childCount) (getChildAt(index) as? SyncBubble)?.recycle()
        super.onDetachedFromWindow()
    }
    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (::state.isInitialized) rows.notifyDataSetChanged()
    }
}
