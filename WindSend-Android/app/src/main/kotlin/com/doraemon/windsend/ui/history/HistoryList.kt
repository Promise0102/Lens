package com.doraemon.windsend.ui.history

import android.animation.ValueAnimator
import android.graphics.drawable.ColorDrawable
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.AbsListView
import android.widget.BaseAdapter
import android.widget.LinearLayout
import android.widget.PopupWindow
import android.widget.TextView
import androidx.core.view.doOnLayout
import com.doraemon.windsend.R
import com.doraemon.windsend.history.HistoryContentType
import com.doraemon.windsend.history.HistoryFileItem
import com.doraemon.windsend.history.TransferHistoryEntry
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.ui.home.ClipboardPullGesture
import com.doraemon.windsend.ui.home.PullList
import com.doraemon.windsend.ui.rust.EntryAction
import com.doraemon.windsend.ui.rust.HistoryCalendar
import com.doraemon.windsend.ui.rust.HistoryTree
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.OverlayContent
import com.doraemon.windsend.ui.rust.RustOverlayWindow
import com.doraemon.windsend.ui.rust.RustUi
import kotlinx.coroutines.CoroutineScope

internal class HistoryListActions(
    val toggle: () -> Unit,
    val primary: (TransferHistoryEntry) -> Unit,
    val folder: (TransferHistoryEntry) -> Unit,
    val file: (TransferHistoryEntry, HistoryFileItem) -> Unit,
    val share: (TransferHistoryEntry) -> Unit,
    val pin: (TransferHistoryEntry) -> Unit,
)

/** Native recycling, focus, pointer capture and scroll reporting. Only stable
 * entry IDs and a saved viewport survive rebinding to a different snapshot. */
internal class HistoryList(
    private val feed: NativeFeed,
    val interactions: HistoryInteractions,
    val scope: CoroutineScope,
    private val viewport: HistoryViewport,
) : PullList(feed.context) {
    private val res = feed.res
    private lateinit var tree: HistoryTree
    private lateinit var calendar: HistoryCalendar
    private var devices = emptyMap<String, DeviceProfile>()
    private lateinit var settings: AppUiSettings
    private var byId = emptyMap<Long, TransferHistoryEntry>()
    private val headerIds = mutableMapOf<String, Long>()
    private var reset = -1
    private var showPinned = false
    private var popup: PopupWindow? = null
    private var menuOwner: HistoryInteraction.Menu? = null
    val expanded = mutableSetOf<Long>()
    lateinit var actions: HistoryListActions
        private set

    private val rows = object : BaseAdapter() {
        override fun getCount() = if (::tree.isInitialized) tree.count else 0
        override fun getItem(position: Int) = tree[position]
        override fun hasStableIds() = true
        override fun getItemId(position: Int): Long {
            val row = tree[position]
            return if (row >= 0) calendar.entries[row].id else
                headerIds.getOrPut(calendar.key(row)) { -(headerIds.size + 1L) }
        }
        override fun areAllItemsEnabled() = false
        override fun isEnabled(position: Int) = active && getItemViewType(position) <= 1
        override fun getViewTypeCount() = 5
        override fun getItemViewType(position: Int) = when (val row = tree[position]) {
            HistoryTree.PINNED -> 1
            HistoryTree.LOADER -> 2
            HistoryTree.END -> 3
            else -> if (row < 0) 4 else 0
        }
        override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
            convertView?.animate()?.cancel()
            convertView?.translationY = 0f
            val row = tree[position]
            return when (row) {
                HistoryTree.PINNED -> (convertView as? Pinned ?: Pinned()).apply { update() }
                HistoryTree.LOADER -> convertView ?: feed.Spinner()
                HistoryTree.END -> convertView ?: feed.text(6, feed.muted).apply {
                    text = res.getString(R.string.history_end_of_list)
                    gravity = Gravity.CENTER
                    minimumHeight = feed.size(19)
                }
                else -> if (row < 0) {
                    (convertView as? TextView ?: feed.text(9, feed.muted, heading = true)).apply {
                        text = formatHistoryDateBucket(res, calendar.dates[row.inv()])
                        val inset = ((this@HistoryList.width - this@HistoryList.paddingLeft -
                            this@HistoryList.paddingRight - feed.size(0)) / 2)
                            .coerceAtLeast(0) + feed.size(10)
                        setPadding(inset, feed.size(11), inset, feed.size(10))
                    }
                } else {
                    val entry = calendar.entries[row]
                    (convertView as? HistoryItemCard ?: HistoryItemCard(feed)).apply {
                        bind(entry, calendar.card(row), entry.resolvePeerDisplayName(devices), this@HistoryList)
                    }
                }
            }
        }
    }

    init {
        layoutDirection = res.configuration.layoutDirection
        adapter = rows
        setRecyclerListener { (it as? HistoryItemCard)?.recycle() }
        setOnScrollListener(object : AbsListView.OnScrollListener {
            override fun onScrollStateChanged(view: AbsListView, scrollState: Int) = Unit
            override fun onScroll(view: AbsListView, first: Int, count: Int, total: Int) {
                if (total == 0 || count == 0 || !active) return
                viewport.first = first
                viewport.inset = (view.getChildAt(0)?.top ?: view.paddingTop) - view.paddingTop
                viewport.last = first + count - 1
            }
        })
    }

    fun owns(entry: TransferHistoryEntry) = active && byId[entry.id] === entry

    fun bind(
        content: HistoryCalendar, layout: HistoryTree, peers: Map<String, DeviceProfile>,
        config: AppUiSettings, visible: Boolean, pinned: Boolean, bottom: Int, scrollReset: Int,
        gesture: ClipboardPullGesture?, callbacks: HistoryListActions,
    ) {
        val first = !::tree.isInitialized
        val restore = if (visible && reset != scrollReset) viewport.first to viewport.inset else null
        val reload = first || calendar !== content
        val changed = reload || tree !== layout || peers != devices || pinned != showPinned || visible != active
        bindPull(gesture, visible)
        actions = callbacks
        settings = config
        if (!visible || reload || interactions.current !== menuOwner) popup?.dismiss()
        val side = feed.px(layout.side.value.toInt())
        setPadding(side, feed.px(layout.top.value.toInt()), side, feed.px(layout.bottom.value.toInt()) + bottom)
        if (changed) {
            val before = if (first || !ValueAnimator.areAnimatorsEnabled()) emptyMap() else
                (0 until childCount).associate { index ->
                    val child = getChildAt(index)
                    getItemIdAtPosition(firstVisiblePosition + index) to child.y
                }
            if (reload) {
                byId = content.entries.associateBy { it.id }
                expanded.retainAll(byId.keys)
            }
            calendar = content
            tree = layout
            devices = peers
            showPinned = pinned
            dividerHeight = feed.px(tree.gap.value.toInt())
            rows.notifyDataSetChanged()
            if (before.isNotEmpty()) doOnLayout {
                if (tree !== layout || !active) return@doOnLayout
                for (i in 0 until childCount) {
                    val child = getChildAt(i)
                    val start = before[getItemIdAtPosition(firstVisiblePosition + i)] ?: continue
                    val shift = start - child.top
                    if (shift != 0f && kotlin.math.abs(shift) <= height) {
                        child.translationY = shift
                        child.animate().translationY(0f).setDuration(RustUi.motion(28, 0f, 0f, 0f).toLong())
                            .setInterpolator { RustUi.easing(it) }.start()
                    }
                }
            }
        }
        if (restore != null) {
            reset = scrollReset
            val position = restore.first.coerceIn(0, (rows.count - 1).coerceAtLeast(0))
            setSelectionFromTop(position, restore.second)
        }
    }

    fun menu(entry: TransferHistoryEntry, anchor: View) {
        if (!owns(entry) || !anchor.isAttachedToWindow) return
        popup?.dismiss()
        val target = HistoryMenuAnchor.Entry(entry.id)
        interactions.openMenu(target)
        val token = interactions.menuAt(target) ?: return
        menuOwner = token
        val panel = RustOverlayWindow(context)
        panel.theme(settings)
        val window = PopupWindow(panel, ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT, true)
        popup = window
        window.setBackgroundDrawable(ColorDrawable(0x35000000))
        window.setOnDismissListener {
            if (popup === window) {
                popup = null
                menuOwner = null
            }
            if (interactions.current === token) interactions.dismiss(token)
        }
        val files = entry.filesPayload
        val scene = RustUi.page(67, intArrayOf(entry.contentType.dbValue, files.items.size,
            files.totalFileCount + files.totalDirectoryCount, HistoryActionPolicy.flags(entry)))
        panel.isCurrent = { it === token && interactions.current === token && owns(entry) }
        panel.bind(token, scene, window::dismiss) { role, _ ->
            val action = EntryAction.entries[role]
            val (label, glyph) = when (action) {
                EntryAction.Primary -> when (entry.contentType) {
                    HistoryContentType.TEXT -> R.string.history_action_copy to "content_copy"
                    HistoryContentType.IMAGE -> R.string.history_action_preview to "image"
                    HistoryContentType.FILE -> R.string.history_action_open to "open_in_new"
                    HistoryContentType.BATCH -> R.string.history_action_details to "description"
                }
                EntryAction.Detail -> R.string.history_action_details to "description"
                EntryAction.Folder -> R.string.history_action_open_folder to "folder"
                EntryAction.Share -> R.string.history_action_share to "share"
                EntryAction.Resend -> R.string.history_action_resend to "send"
                EntryAction.Pin -> if (entry.isPinned) R.string.history_action_unpin to "push_pin"
                    else R.string.history_action_pin to "push_pin_outlined"
                EntryAction.Delete -> R.string.history_action_delete to "delete"
                EntryAction.Divider -> return@bind OverlayContent()
            }
            OverlayContent(res.getString(label), glyph) {
                if (owns(entry)) interactions.selectMenuItem(token) {
                    when (action) {
                        EntryAction.Primary -> actions.primary(entry)
                        EntryAction.Detail -> interactions.openFromList(entry)
                        EntryAction.Folder -> actions.folder(entry)
                        EntryAction.Share -> actions.share(entry)
                        EntryAction.Resend -> interactions.show(HistoryInteraction.Resend(HistoryEntrySource.Row(entry)))
                        EntryAction.Pin -> actions.pin(entry)
                        EntryAction.Delete -> interactions.show(HistoryInteraction.Delete(HistoryEntrySource.Row(entry)))
                        EntryAction.Divider -> Unit
                    }
                }
                window.dismiss()
            }
        }
        window.showAtLocation(anchor, Gravity.CENTER, 0, 0)
    }

    override fun onDetachedFromWindow() {
        popup?.dismiss()
        for (index in 0 until childCount) (getChildAt(index) as? HistoryItemCard)?.recycle()
        super.onDetachedFromWindow()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        if (::tree.isInitialized) rows.notifyDataSetChanged()
    }

    private inner class Pinned : LinearLayout(context) {
        private val title = feed.text(9, feed.accent, heading = true)
        private val chevron = feed.Art()
        init {
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = feed.size(19)
            isFocusable = true
            val size = feed.size(14)
            addView(feed.Art().apply { bind("push_pin", feed.accent) }, size, size)
            addView(title, LinearLayout.LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
            chevron.bind("expand_more", feed.accent)
            addView(chevron, size, size)
            setOnClickListener { if (active) actions.toggle() }
        }
        fun update() {
            title.text = res.getString(R.string.history_section_pinned, tree.pinned)
            val angle = if (showPinned) 180f else 0f
            if (isAttachedToWindow && ValueAnimator.areAnimatorsEnabled())
                chevron.animate().rotation(angle).setDuration(RustUi.motion(28, 0f, 0f, 0f).toLong())
                    .setInterpolator { RustUi.easing(it) }.start()
            else chevron.rotation = angle
        }
    }
}
