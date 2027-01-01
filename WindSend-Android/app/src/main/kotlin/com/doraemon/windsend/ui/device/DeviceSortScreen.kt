package com.doraemon.windsend.ui.device

import android.animation.ValueAnimator
import android.content.Context
import android.content.res.Resources
import android.graphics.Canvas
import android.graphics.Rect
import android.graphics.drawable.ColorDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.BaseAdapter
import android.widget.LinearLayout
import android.widget.ListView
import androidx.compose.material3.ColorScheme
import androidx.core.view.doOnLayout
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.runtime.PullSyncTarget
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import kotlin.math.roundToInt

/** Bind opaque slots at update or swap time, never on scroll. */
internal class SortPage(
    devices: List<DeviceProfile>, order: List<String>, first: Boolean, width: Int, scale: Float,
    dragging: String? = null, from: String? = null, target: Int = -1,
) {
    private val peers = devices.distinctBy { it.id }
    private val slots = peers.withIndex().associate { it.value.id to it.index }
    val tree = RustUi.page(65, IntArray(7 + order.size).apply {
        this[0] = first.bit()
        this[1] = slots[dragging] ?: -1
        this[2] = slots[from] ?: -1
        this[3] = target
        this[4] = width
        this[5] = (scale * 1000).roundToInt()
        this[6] = peers.size
        order.forEachIndexed { index, id -> this[7 + index] = slots[id] ?: -1 }
    })
    val rows = List(peers.size) { peers[tree[18 + it * 2]] }
    val order = rows.map { it.id }
    val moved get() = tree[14] != 0
    val active get() = tree[15]
    fun actions(index: Int) = tree[19 + index * 2]
}

internal class DeviceSortScreen(context: Context, res: Resources, colors: ColorScheme) :
    DevicePage(context, res, colors, R.string.device_sort_title) {
    private var devices = emptyList<DeviceProfile>()
    private var followsFirst = false
    private var save: (List<String>) -> Unit = {}
    private val ids = mutableMapOf<String, Long>()
    private var drag: String? = null
    private var pointer = -1
    private var touchY = 0f
    private var grab = 0f
    private lateinit var page: SortPage
    private val hint = label("", muted)
    private val adapter = object : BaseAdapter() {
        override fun getCount() = if (::page.isInitialized) page.rows.size else 0
        override fun getItem(position: Int) = page.rows[position]
        override fun hasStableIds() = true
        override fun getItemId(position: Int) = ids.getValue(getItem(position).id)
        override fun getView(position: Int, recycled: View?, parent: ViewGroup) =
            (recycled as? PeerRow ?: PeerRow()).apply { bind(getItem(position), position) }
    }

    private val list = object : ListView(context) {
        init {
            id = android.R.id.list
            setItemsCanFocus(true)
            divider = ColorDrawable(0)
            clipToPadding = false
        }
        override fun dispatchTouchEvent(event: MotionEvent): Boolean {
            if (!current) return true
            if (event.actionMasked == MotionEvent.ACTION_DOWN) {
                pointer = event.getPointerId(0)
                touchY = event.y
                val index = pointToPosition(event.x.toInt(), event.y.toInt()) - firstVisiblePosition
                val row = getChildAt(index) as? PeerRow
                if (row != null && row.onHandle(event)) {
                    begin(row)
                    return true
                }
            }
            val finger = event.findPointerIndex(pointer)
            if (finger >= 0) touchY = event.getY(finger)
            if (drag == null) {
                if (event.actionMasked == MotionEvent.ACTION_UP || event.actionMasked == MotionEvent.ACTION_CANCEL)
                    pointer = -1
                return super.dispatchTouchEvent(event)
            }
            if (finger < 0 || event.actionMasked == MotionEvent.ACTION_CANCEL ||
                event.actionMasked == MotionEvent.ACTION_UP ||
                event.actionMasked == MotionEvent.ACTION_POINTER_UP && event.actionIndex == finger) {
                val cancel = MotionEvent.obtain(event)
                cancel.action = MotionEvent.ACTION_CANCEL
                super.dispatchTouchEvent(cancel)
                cancel.recycle()
                end()
            } else if (event.actionMasked == MotionEvent.ACTION_MOVE) step()
            return true
        }
    }

    init {
        addView(hint, LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT)
        addView(list, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))
        list.adapter = adapter
    }

    fun bind(peers: List<DeviceProfile>, pull: PullSyncTarget, visible: Boolean, onBack: () -> Unit,
        onConfirm: (List<String>) -> Unit) {
        bindOwner(visible, onBack)
        save = onConfirm
        if (!visible && drag != null) end()
        val first = pull == PullSyncTarget.FirstDevice
        if (::page.isInitialized && devices == peers && first == followsFirst) return
        devices = peers
        for (d in devices) ids.getOrPut(d.id) { ids.size.toLong() }
        followsFirst = first
        plan()
    }

    override fun confirm() {
        if (drag != null) return
        save(page.order)
        finishPage()
    }

    override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
        super.onSizeChanged(w, h, oldw, oldh)
        if (w != oldw && ::page.isInitialized) post { if (isAttachedToWindow) plan() }
    }

    private fun plan(from: String? = null, to: Int = -1, focus: Int = 0) {
        val order = if (::page.isInitialized) page.order else emptyList()
        val dp = if (width > 0) (width / density).toInt() else res.configuration.screenWidthDp
        val next = SortPage(devices, order, followsFirst, dp, res.configuration.fontScale, drag, from, to)
        if (next.active < 0) {
            drag = null
            list.parent?.requestDisallowInterceptTouchEvent(false)
        }
        val old = if (next.moved) (0 until list.childCount).associate { i ->
            val row = list.getChildAt(i) as PeerRow
            row.idKey to row.y
        } else emptyMap()
        page = next
        val tree = page.tree
        chrome(tree)
        val pad = px(tree[4])
        hint.textSize = tree[13].toFloat()
        hint.text = res.getString(R.string.device_sort_hint) + if (tree[6] != 0)
            "\n" + res.getString(R.string.device_sort_pull_sync_hint) else ""
        hint.setPadding(pad, px(tree[16]), pad, px(tree[16]))
        list.setPadding(pad, 0, pad, pad)
        list.dividerHeight = px(tree[8])
        adapter.notifyDataSetChanged()
        if (next.moved && focus != 0) list.setSelection(to)
        list.doOnLayout {
            if (page !== next) return@doOnLayout
            for (index in 0 until list.childCount) {
                val row = list.getChildAt(index) as PeerRow
                if (row.idKey == drag) row.translationY = touchY - grab - row.top
                else if (old.containsKey(row.idKey)) {
                    if (ValueAnimator.areAnimatorsEnabled()) {
                        row.translationY = old.getValue(row.idKey) - row.top
                        row.animate().translationY(0f).setDuration(RustUi.motion(28, 0f, 0f, 0f).toLong())
                            .setInterpolator { RustUi.easing(it) }.start()
                    }
                }
                if (focus != 0 && from == row.idKey) row.focusAction(focus)
            }
        }
    }

    private fun begin(row: PeerRow) {
        if (drag != null || !current || pointer < 0 || row.idKey !in page.order) return
        grab = touchY - row.y
        drag = row.idKey
        list.parent?.requestDisallowInterceptTouchEvent(true)
        list.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        plan()
    }

    private fun end() {
        drag = null
        pointer = -1
        plan()
    }

    private fun step() {
        val peer = drag ?: return
        if (!current || list.isLayoutRequested) return
        val index = page.active
        val offset = index - list.firstVisiblePosition
        val row = list.getChildAt(offset) as? PeerRow ?: return end()
        if (row.idKey != peer) return end()
        val prev = list.getChildAt(offset - 1)
        val next = list.getChildAt(offset + 1)
        val slots = intArrayOf(index, page.rows.size, row.top, row.height, prev?.top ?: 0, prev?.height ?: 0,
            next?.top ?: 0, next?.height ?: 0, 0, list.paddingTop, list.height - list.paddingBottom)
        RustUi.place(6, touchY - grab - row.top, slots)
        if (slots[0] >= 0) {
            plan(peer, slots[0])
            list.performHapticFeedback(HapticFeedbackConstants.CLOCK_TICK)
        } else {
            row.translationY = Float.fromBits(slots[1])
            val scroll = Float.fromBits(slots[2]).roundToInt()
            if (scroll != 0) {
                list.scrollListBy(scroll)
                if (row.idKey == peer) row.translationY = touchY - grab - row.top
            }
        }
    }

    private inner class PeerRow : LinearLayout(context) {
        var idKey = ""
        private val identity = Icon("computer")
        private val name = label("", ink)
        private val address = label("", muted)
        private val up = Icon("arrow_upward", R.string.device_sort_move_up)
        private val down = Icon("arrow_downward", R.string.device_sort_move_down)
        private val handle = Icon("drag_handle", R.string.device_sort_drag_handle)
        private val details = LinearLayout(context)
        private val buttons = LinearLayout(context)

        init {
            setWillNotDraw(false)
            gravity = Gravity.CENTER_VERTICAL or Gravity.END
            val text = LinearLayout(context).apply {
                orientation = VERTICAL
                address.maxLines = 1
                address.ellipsize = TextUtils.TruncateAt.END
                addView(name)
                addView(address)
            }
            details.gravity = Gravity.CENTER_VERTICAL
            details.addView(identity)
            details.addView(text, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
            for (action in listOf(up, down, handle)) buttons.addView(action)
            addView(details)
            addView(buttons)
            setOnLongClickListener { begin(this); drag == idKey }
            up.setOnClickListener { move(-1, up) }
            down.setOnClickListener { move(1, down) }
        }

        fun onHandle(event: MotionEvent): Boolean {
            val bounds = Rect()
            handle.getHitRect(bounds)
            list.offsetDescendantRectToMyCoords(buttons, bounds)
            return bounds.contains(event.x.toInt(), event.y.toInt())
        }

        private fun move(by: Int, action: View) {
            if (drag != null || !current) return
            val index = page.order.indexOf(idKey)
            if (index >= 0) plan(idKey, index + by, if (action.hasFocus()) by else 0)
        }

        fun focusAction(by: Int) {
            val preferred = if (by < 0) up else down
            if (!preferred.requestFocus()) (if (by < 0) down else up).requestFocus()
        }

        fun bind(peer: DeviceProfile, index: Int) {
            animate().cancel()
            idKey = peer.id
            val spec = page.tree
            val active = index == page.active
            val stack = spec[7] != 0
            orientation = if (stack) VERTICAL else HORIZONTAL
            details.layoutParams = if (stack) LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT)
                else LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f)
            buttons.layoutParams = LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT)
            val size = px(spec[1])
            for (v in listOf(identity, up, down, handle)) v.layoutParams = LayoutParams(size, size)
            val enabled = page.actions(index)
            up.isEnabled = enabled and 1 != 0
            down.isEnabled = enabled and 2 != 0
            up.alpha = if (up.isEnabled) 1f else 0.38f
            down.alpha = if (down.isEnabled) 1f else 0.38f
            name.textSize = spec[12].toFloat()
            address.textSize = spec[13].toFloat()
            identity.show(if (peer.isRelayOnly) "cloud" else "computer")
            name.text = peer.name
            address.text = when {
                peer.isRelayOnly -> res.getString(R.string.device_subtitle_relay_only, peer.displayAuthority)
                peer.canUseRelay -> res.getString(R.string.device_subtitle_with_relay, peer.displayAuthority)
                else -> peer.displayAuthority
            }
            val pad = px(spec[17])
            setPadding(pad, pad, pad, pad)
            translationY = 0f
            elevation = px(if (active) spec[10] else spec[9]).toFloat()
            scaleX = if (active) spec[11] / 1000f else 1f
            scaleY = scaleX
            invalidate()
        }

        override fun onDraw(canvas: Canvas) {
            painter.draw(canvas, this, edge, 22, if (idKey == drag) raised else paper, ink,
                phase = page.tree[16].toFloat())
        }
    }
}
