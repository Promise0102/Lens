package com.doraemon.windsend.ui.home

import android.view.View
import android.view.ViewGroup
import android.widget.AbsListView
import android.widget.BaseAdapter
import android.widget.LinearLayout
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.transfer.ActiveTransferState
import com.doraemon.windsend.transfer.TransferId
import com.doraemon.windsend.ui.device.deviceAddressLabel
import com.doraemon.windsend.ui.device.transferProgress
import com.doraemon.windsend.ui.rust.DeviceButton
import com.doraemon.windsend.ui.rust.DeviceTree
import com.doraemon.windsend.ui.rust.HomeTree
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.PanelStyle
import com.doraemon.windsend.ui.rust.PanelView
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.render

internal class DeviceViewport(val scroll: IntArray) {
    var width by mutableIntStateOf(0)
    var free by mutableIntStateOf(-1)
}

/** No device, credential or transfer identifier crosses the native boundary.
 * Byte progress updates do not change this plan. */
internal class TransferSlots(peers: List<String>, recipients: List<String>) {
    private val rows: List<IntArray>
    init {
        val positions = peers.withIndex().associate { it.value to it.index }
        val plan = RustUi.page(73, intArrayOf(peers.size) + recipients.map { positions[it] ?: -1 })
        var at = 0
        rows = List(peers.size) { IntArray(plan[at++]) { plan[at++] } }
        check(at == plan.size)
    }
    operator fun get(index: Int) = rows[index]
}

/** Reordering and expanding preserve a card. Replacing the destination or
 * re-adding a removed peer invalidates pending presses and accessibility focus. */
internal class PeerOwners {
    private class Owner(val profile: DeviceProfile, val token: Long)
    private var entries = emptyMap<String, Owner>()
    private var next = 1L
    fun update(peers: List<DeviceProfile>) {
        entries = peers.associate { peer ->
            val old = entries[peer.id]
            peer.id to (old?.takeIf { it.profile === peer || it.profile.copy(unfolded = peer.unfolded) == peer }
                ?: Owner(peer, next++))
        }
    }
    fun token(id: String) = entries.getValue(id).token
    fun current(id: String, token: Long) = entries[id]?.token == token
}

internal class DeviceList(
    private val feed: NativeFeed,
    private val theme: PanelStyle,
    private val viewport: DeviceViewport,
) : PullList(feed.context) {
    private val res = feed.res
    private val owners = PeerOwners()
    private var devices = emptyList<DeviceProfile>()
    private lateinit var tree: HomeTree
    private lateinit var slots: TransferSlots
    private var transfers = emptyList<ActiveTransferState>()
    private lateinit var click: (DeviceProfile, DeviceButton, Boolean) -> Unit
    private lateinit var cancel: (TransferId) -> Unit
    private val rows = object : BaseAdapter() {
        override fun getCount() = devices.size
        override fun getItem(position: Int) = devices[position]
        override fun hasStableIds() = true
        override fun getItemId(position: Int) = owners.token(devices[position].id)
        override fun getView(position: Int, reusable: View?, parent: ViewGroup): View =
            (reusable as? Card ?: Card()).apply { show(position, getItemId(position)) }
    }

    init {
        layoutDirection = res.configuration.layoutDirection
        adapter = rows
        setOnScrollListener(object : AbsListView.OnScrollListener {
            override fun onScrollStateChanged(view: AbsListView, scrollState: Int) = Unit
            override fun onScroll(view: AbsListView, first: Int, count: Int, total: Int) {
                if (!active || count == 0) return
                viewport.scroll[0] = first
                viewport.scroll[1] = getChildAt(0).top - paddingTop
                viewport.width = width
                viewport.free = if (first + count == total) height - paddingBottom - getChildAt(count - 1).bottom else -1
            }
        })
    }

    fun bind(
        peers: List<DeviceProfile>, layout: HomeTree, requests: List<ActiveTransferState>, order: TransferSlots,
        bottom: Int, visible: Boolean, gesture: ClipboardPullGesture?,
        onCancel: (TransferId) -> Unit, onClick: (DeviceProfile, DeviceButton, Boolean) -> Unit,
    ) {
        val first = !::tree.isInitialized
        val restore = devices.isEmpty() && peers.isNotEmpty()
        val changed = first || tree !== layout || devices !== peers || slots !== order || transfers != requests || active != visible
        bindPull(gesture, visible)
        cancel = onCancel
        click = onClick
        setPadding(paddingLeft, feed.px(layout.top), paddingRight, bottom)
        if (!changed) return
        if (devices !== peers) owners.update(peers)
        tree = layout
        slots = order
        transfers = requests
        devices = peers
        dividerHeight = feed.px(layout.gap)
        rows.notifyDataSetChanged()
        if (restore) setSelectionFromTop(viewport.scroll[0].coerceIn(0, peers.lastIndex), viewport.scroll[1])
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        if (::tree.isInitialized) {
            val width = MeasureSpec.getSize(widthMeasureSpec)
            val inset = maxOf(feed.px(tree.side), (width - feed.px(tree.maxWidth)) / 2)
            setPadding(inset, paddingTop, inset, paddingBottom)
        }
        super.onMeasure(widthMeasureSpec, heightMeasureSpec)
    }

    private inner class Card : LinearLayout(context) {
        private val main = PanelView(context)
        private var tasks = emptyList<TransferId>()
        init {
            orientation = VERTICAL
            addView(main, LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT)
        }
        fun show(position: Int, token: Long) {
            val device = devices[position]
            fun live() = active && isShown && main.tag == token && owners.current(device.id, token)
            main.owner(token)
            main.deviceCard(res, theme, device, tree.rows[position], active) { role, held ->
                if (live()) click(device, role, held)
            }
            val queue = slots[position]
            val ids = queue.map { transfers[it].transferId }
            if (ids != tasks) {
                removeViews(1, childCount - 1)
                tasks = ids
                for (id in ids) addView(PanelView(context), LayoutParams(LayoutParams.MATCH_PARENT,
                    LayoutParams.WRAP_CONTENT).apply { topMargin = feed.px(tree.transferGap) })
            }
            queue.forEachIndexed { index, at ->
                val item = transfers[at]
                (getChildAt(index + 1) as PanelView).transferProgress(res, theme, item) {
                    if (live() && tasks.getOrNull(index) == item.transferId &&
                        transfers.any { it.transferId == item.transferId && it.deviceId == device.id }) cancel(item.transferId)
                }
            }
        }
    }
}

private fun PanelView.deviceCard(
    res: android.content.res.Resources, theme: PanelStyle, device: DeviceProfile, tree: DeviceTree,
    active: Boolean, click: (DeviceButton, Boolean) -> Unit,
) {
    val state = when (tree.state) {
        1 -> "灵动岛已连接"
        2 -> "等待电脑互联 · 正在重试"
        3 -> "正在连接灵动岛"
        4 -> "其他电脑正在后台互联"
        5 -> "接收灵动岛文件"
        else -> ""
    }
    val note = when (tree.hint) {
        1, 3 -> "仅在应用前台接收文件，不同步剪贴板"
        2 -> "请确认电脑已开启互联，端口 6780 可用"
        4 -> "后台互联可在连续剪贴板同步页管理"
        5 -> "点连接以选择这台电脑"
        else -> ""
    }
    val more = res.getString(R.string.home_more_options)
    val folder = res.getString(R.string.device_menu_send_folder)
    val buttons = tree.buttons.map { (button, enabled) ->
        val (role, label) = when (button) {
            DeviceButton.Header -> "open" to ""
            DeviceButton.Compose -> "text" to res.getString(R.string.device_action_quick_text)
            DeviceButton.More -> "more" to more
            DeviceButton.Retry -> "retry" to "重试"
            DeviceButton.Connect -> "connect" to if (tree.selected) "暂停" else "连接"
            DeviceButton.Copy -> "copy" to res.getString(R.string.device_action_copy)
            DeviceButton.Push -> "push" to res.getString(R.string.device_action_push)
            DeviceButton.Files -> "files" to res.getString(R.string.device_action_transfer_file)
        }
        val longLabel = when (button) {
            DeviceButton.Header -> more
            DeviceButton.Files -> folder
            else -> null
        }
        UiAction(role, label, active && enabled, longLabel?.let { { click(button, true) } }) {
            click(button, false)
        }.apply { holdLabel = longLabel }
    }
    render(theme, "device", device.name, deviceAddressLabel(res, device), status = state, hint = note,
        connected = tree.connected, open = device.unfolded, busyDelay = tree.busyDelay,
        relay = device.isRelayOnly, actions = buttons)
}
