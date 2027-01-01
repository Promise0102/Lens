package com.doraemon.windsend.ui.history

import android.content.res.Resources
import android.graphics.Canvas
import android.text.InputType
import android.text.TextUtils
import android.view.Gravity
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.inputmethod.EditorInfo
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ScrollView
import androidx.core.view.SoftwareKeyboardControllerCompat
import androidx.core.widget.doAfterTextChanged
import com.doraemon.windsend.R
import com.doraemon.windsend.history.HistoryDirectionFilter
import com.doraemon.windsend.history.HistoryPeerOption
import com.doraemon.windsend.history.HistoryTabFilter
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.ui.home.PullHost
import com.doraemon.windsend.ui.rust.Body
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.PanelRow
import com.doraemon.windsend.ui.rust.PanelView
import com.doraemon.windsend.ui.rust.Prompt
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.TaggedEditor
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.render

/** A retained editor keeps IME composition across paging, refresh and query
 * changes. The control area scrolls independently when the viewport shrinks. */
internal class HistoryWindow(
    private val feed: NativeFeed,
    private val actions: HistoryInteractions,
    val content: PullHost<HistoryList>,
) : LinearLayout(feed.context) {
    private val res = feed.res
    private val toolbar = PanelView(context)
    private val search = LinearLayout(context)
    private val back = PanelView(context)
    private val clear = PanelView(context)
    private val tabs = PanelView(context)
    private val filters = PanelView(context)
    private val peers = PanelView(context)
    private val reset = PanelView(context)
    private val status = PanelView(context)
    private val spinner = feed.Spinner()
    private val message = ScrollView(context)
    private var binding = false
    private var active = false
    private var change: (String) -> Unit = {}
    private val plan = RustUi.page(78, intArrayOf(res.configuration.screenWidthDp, feed.scale))
    private val query = object : TaggedEditor(feed.context) {
        override fun onDraw(canvas: Canvas) {
            val saved = canvas.save()
            canvas.translate(scrollX.toFloat(), scrollY.toFloat())
            val color = if (isFocused) feed.accent else feed.edge
            feed.painter.draw(canvas, this, color, 7, feed.paper, color, if (isFocused) 1f else 0f)
            canvas.restoreToCount(saved)
            super.onDraw(canvas)
        }
    }

    init {
        orientation = VERTICAL
        layoutDirection = res.configuration.layoutDirection
        setBackgroundColor(feed.surface)
        val controls = LinearLayout(context).apply { orientation = VERTICAL }
        val strip = LinearLayout(context).apply { gravity = Gravity.CENTER_VERTICAL }
        val side = feed.px(plan[0])
        val pad = feed.px(plan[1])
        search.gravity = Gravity.CENTER_VERTICAL
        search.visibility = GONE
        search.addView(back, side, side)
        query.apply {
            background = null
            setSingleLine()
            textLocales = res.configuration.locales
            textSize = plan[2].toFloat()
            isSaveEnabled = false
            importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
            inputType = InputType.TYPE_CLASS_TEXT
            imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_ACTION_SEARCH
            hint = res.getString(R.string.history_search_placeholder)
            setTextColor(feed.ink)
            setHintTextColor(feed.muted)
            setPadding(pad, pad, pad, pad)
            minimumHeight = side
            doAfterTextChanged { if (!binding && active && isShown) change(it.toString()) }
            setOnEditorActionListener { _, id, _ ->
                if (id == EditorInfo.IME_ACTION_SEARCH) hideKeyboard()
                id == EditorInfo.IME_ACTION_SEARCH
            }
        }
        search.addView(query, LayoutParams(0, WRAP_CONTENT, 1f))
        search.addView(clear, side, side)
        strip.setPadding(pad, pad, pad, pad)
        strip.addView(filters, feed.px(plan[3]), WRAP_CONTENT)
        strip.addView(peers, LayoutParams(feed.px(plan[4]), WRAP_CONTENT).apply { marginStart = pad })
        strip.addView(reset, side, side)
        val horizontal = HorizontalScrollView(context).apply {
            addView(strip, WRAP_CONTENT, WRAP_CONTENT)
        }
        controls.addView(toolbar)
        controls.addView(search)
        controls.addView(tabs)
        controls.addView(horizontal)
        val top = object : ScrollView(context) {
            override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
                val available = MeasureSpec.getSize(heightMeasureSpec)
                val bound = if (MeasureSpec.getMode(heightMeasureSpec) == MeasureSpec.UNSPECIFIED)
                    heightMeasureSpec else MeasureSpec.makeMeasureSpec(available * plan[5] / 100, MeasureSpec.AT_MOST)
                super.onMeasure(widthMeasureSpec, bound)
            }
        }
        top.addView(controls, MATCH_PARENT, WRAP_CONTENT)
        addView(top, MATCH_PARENT, WRAP_CONTENT)
        message.isFillViewport = true
        message.addView(FrameLayout(context).apply {
            setPadding(pad, pad, pad, pad)
            addView(status, FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.CENTER))
        }, MATCH_PARENT, WRAP_CONTENT)
        val body = FrameLayout(context)
        body.addView(content)
        body.addView(message)
        body.addView(spinner, FrameLayout.LayoutParams(side, side, Gravity.CENTER))
        addView(body, LayoutParams(MATCH_PARENT, 0, 1f))
    }

    private val keyboard = SoftwareKeyboardControllerCompat(query)
    private fun hideKeyboard() = keyboard.hide()

    fun bind(
        current: Boolean, body: Body, filter: HistoryFilterState, searching: Boolean, raw: String,
        options: List<HistoryPeerOption>, devices: Map<String, DeviceProfile>, onBack: () -> Unit,
        onSearch: (Boolean) -> Unit, onQuery: (String) -> Unit, onTab: (HistoryTabFilter) -> Unit,
        onDirection: (HistoryDirectionFilter) -> Unit, resetBar: () -> Unit, resetAll: () -> Unit, retry: () -> Unit,
    ) {
        active = current
        change = onQuery
        val state = intArrayOf(searching.bit(), raw.isNotEmpty().bit(), 0)
        RustUi.place(22, 0f, state)
        val editing = state[0] != 0
        val entering = current && editing && search.visibility != VISIBLE
        if ((!current || !editing) && query.hasFocus()) {
            query.clearFocus()
            hideKeyboard()
        }
        search.visibility = if (editing) VISIBLE else GONE
        toolbar.visibility = if (state[2] != 0) VISIBLE else GONE
        clear.visibility = if (state[1] != 0) VISIBLE else GONE
        val style = feed.style
        fun button(role: String, text: Int, tap: () -> Unit) = UiAction(role, res.getString(text), current, tap = tap)
        if (editing) {
            back.render(style, "tool", actions = listOf(button("back", R.string.common_back) { onSearch(false) }))
            clear.render(style, "tool", actions = listOf(button("cancel", R.string.common_clear) { change("") }))
            if (!TextUtils.equals(query.text, raw)) {
                binding = true
                try { query.setText(raw); query.setSelection(raw.length) } finally { binding = false }
            }
            if (entering) query.post {
                if (active && query.isShown && query.requestFocus())
                    keyboard.show()
            }
        } else toolbar.render(style, "toolbar", res.getString(R.string.history_title), actions = listOf(
            button("back", R.string.common_back, onBack),
            button("search", R.string.history_search) { onSearch(true) },
            button("more", R.string.history_more_actions) { actions.openMenu(HistoryMenuAnchor.Toolbar) },
        ))
        tabs.render(style, "segments", selection = filter.tab.ordinal, actions = listOf(
            R.string.history_tab_all, R.string.history_tab_text, R.string.history_tab_files,
        ).mapIndexed { i, label -> button(i.toString(), label) { onTab(HistoryTabFilter.entries[i]) } })
        filters.render(style, "segments", selection = filter.direction.ordinal, actions = listOf(
            R.string.history_filter_all, R.string.history_filter_sent, R.string.history_filter_received,
        ).mapIndexed { i, label -> button(i.toString(), label) { onDirection(HistoryDirectionFilter.entries[i]) } })
        val peer = filter.peerDeviceId
        peers.visibility = if (options.isEmpty()) GONE else VISIBLE
        if (options.isNotEmpty()) {
            val label = if (peer == null) res.getString(R.string.history_filter_device_all)
                else options.firstOrNull { it.deviceId == peer }?.resolveDisplayName(devices) ?: devices[peer]?.name ?: peer
            peers.render(style, "row", label, glyph = "devices", connected = peer != null,
                actions = listOf(UiAction("main", enabled = current) { actions.openMenu(HistoryMenuAnchor.DeviceFilter) }))
        }
        reset.visibility = if (peer != null || filter.direction != HistoryDirectionFilter.ALL) VISIBLE else GONE
        reset.render(style, "tool", actions = listOf(button("cancel", R.string.history_filter_reset, resetBar)))
        content.visibility = if (body == Body.Content) VISIBLE else GONE
        spinner.visibility = if (body == Body.Loading) VISIBLE else GONE
        message.visibility = if (body == Body.Empty || body == Body.Failed) VISIBLE else GONE
        if (message.visibility == VISIBLE) when {
            body == Body.Failed -> status.render(style, "history_error",
                res.getString(R.string.history_load_failed_title), res.getString(R.string.history_load_failed_body),
                actions = listOf(button("retry", R.string.common_retry, retry)))
            filter.hasActiveFilter -> status.render(style, "history_filter",
                res.getString(R.string.history_filtered_empty_title), res.getString(R.string.history_filtered_empty_body),
                actions = listOf(button("reset", R.string.history_filter_reset, resetAll)))
            else -> status.render(style, "history_empty", res.getString(R.string.history_empty_title),
                res.getString(R.string.history_empty_body))
        }
    }
}

internal fun Resources.historyMenu(
    token: HistoryInteraction.Menu, interactions: HistoryInteractions,
    options: List<HistoryPeerOption>, devices: Map<String, DeviceProfile>, onPeer: (String?) -> Unit,
): Prompt {
    fun choice(label: String, glyph: String?, owner: Any? = null, select: () -> Unit) =
        PanelRow("row", label, glyph = glyph, owner = owner, actions = listOf(UiAction("main") {
            interactions.selectMenuItem(token, select)
        }))
    val rows = when (token.anchor) {
        HistoryMenuAnchor.Toolbar -> listOf(
            choice(getString(R.string.history_menu_cleanup), "cleaning_services") {
                interactions.show(HistoryInteraction.Cleanup())
            },
            choice(getString(R.string.history_menu_clear), "delete_sweep") {
                interactions.show(HistoryInteraction.Clear())
            },
        )
        HistoryMenuAnchor.DeviceFilter -> buildList {
            add(choice(getString(R.string.history_filter_device_all), "devices") { onPeer(null) })
            for (peer in options) add(choice(peer.resolveDisplayName(devices), "computer", peer) { onPeer(peer.deviceId) })
        }
        is HistoryMenuAnchor.Entry -> error("Entry menus belong to their recycled card")
    }
    val dismiss = { interactions.dismiss(token); Unit }
    return Prompt(dismiss, rows = rows, actions = listOf(UiAction("plain", getString(R.string.common_cancel), tap = dismiss)),
        owner = token)
}
