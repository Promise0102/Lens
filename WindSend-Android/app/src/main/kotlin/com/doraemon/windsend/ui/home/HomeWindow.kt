package com.doraemon.windsend.ui.home

import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import com.doraemon.windsend.R
import com.doraemon.windsend.ui.feedback.ActionFeedback
import com.doraemon.windsend.ui.rust.Body
import com.doraemon.windsend.ui.rust.HomeCommand
import com.doraemon.windsend.ui.rust.HomeTree
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.PanelPopup
import com.doraemon.windsend.ui.rust.PanelView
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.render

internal class HomeWindow(private val feed: NativeFeed, viewport: DeviceViewport) : FrameLayout(feed.context) {
    private val res = feed.res
    val content = PullHost(feed, DeviceList(feed, feed.style, viewport))
    private val toolbar = PanelView(context)
    private val top = ScrollView(context)
    private val title = PanelView(context)
    private val popup = PanelPopup(feed, toolbar)
    private val status = PanelView(context)
    private val empty = ScrollView(context)
    private val plus = PanelView(context)
    private val notice = FeedbackNotice(feed)
    private var side = 0
    private var maxWidth = 0
    private lateinit var frame: IntArray

    init {
        layoutDirection = res.configuration.layoutDirection
        setBackgroundColor(feed.surface)
        top.addView(LinearLayout(context).apply {
            orientation = LinearLayout.VERTICAL
            addView(toolbar)
            addView(title)
        }, MATCH_PARENT, WRAP_CONTENT)
        empty.isFillViewport = true
        empty.addView(FrameLayout(context).apply {
            addView(status, LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.CENTER))
        }, MATCH_PARENT, WRAP_CONTENT)
        addView(top)
        addView(content)
        addView(empty)
        addView(notice)
        addView(plus)
    }

    fun bind(tree: HomeTree, header: List<UiAction>, dark: Boolean,
             menu: HomeCommand?, choices: List<UiAction>, colors: List<String>, close: () -> Unit,
             feedback: ActionFeedback?, actions: FeedbackActions, inTitle: Boolean, run: (HomeCommand) -> Unit) {
        side = feed.px(tree.addSize)
        maxWidth = feed.px(tree.maxWidth)
        toolbar.render(feed.style, "header", res.getString(if (tree.drawHeader) R.string.app_name else R.string.home_title),
            open = !tree.drawHeader && !dark, actions = header)
        popup.bind(menu, "home_menu", tree.popupWidth, choices, colors, close)
        title.visibility = if (inTitle && feedback != null) VISIBLE else GONE
        if (inTitle && feedback != null) title.notice(feed, feedback, actions, true, true)
        else if (title.tag != null) title.owner(Long.MIN_VALUE)
        notice.bind(feedback.takeUnless { inTitle }, actions, immediate = inTitle)
        plus.visibility = if (side > 0) VISIBLE else GONE
        if (side > 0) plus.render(feed.style, "plus", actions = listOf(
            UiAction("add", res.getString(R.string.home_add_device)) { run(HomeCommand.Add) }))
        content.visibility = if (tree.body == Body.Content) VISIBLE else GONE
        empty.visibility = if (tree.body == Body.Empty || tree.body == Body.Failed) VISIBLE else GONE
        if (empty.visibility == VISIBLE) {
            val x = feed.px(tree.stateX)
            val y = feed.px(tree.stateY)
            empty.setPadding(x, y, x, y)
            val buttons = tree.stateActions.map { command ->
                val label = when (command) {
                    HomeCommand.Add -> R.string.home_add_device
                    HomeCommand.Restore -> R.string.home_restore_from_backup
                    HomeCommand.Retry -> R.string.common_retry
                    HomeCommand.Diagnostics -> R.string.feedback_action_diagnostics
                    else -> error("Unknown status action")
                }
                UiAction(command.role, res.getString(label)) { run(command) }
            }
            val start = tree.body == Body.Empty
            status.render(feed.style, if (start) "empty" else "home_error",
                if (start) res.getString(R.string.home_empty_title) else "",
                res.getString(if (start) R.string.home_empty_body else R.string.err_device_load_failed), actions = buttons)
        }
    }

    private fun exact(px: Int) = MeasureSpec.makeMeasureSpec(px, MeasureSpec.EXACTLY)
    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val w = MeasureSpec.getSize(widthMeasureSpec)
        val h = MeasureSpec.getSize(heightMeasureSpec)
        val cap = MeasureSpec.makeMeasureSpec(h, MeasureSpec.AT_MOST)
        val narrow = minOf(w, maxWidth)
        top.measure(exact(w), cap)
        val showing = notice.visibility == VISIBLE
        if (showing) notice.measure(exact(narrow), cap)
        frame = RustUi.page(80, intArrayOf(w, h, (feed.density * 1000).toInt(), feed.rtl.bit(),
            top.measuredHeight, side, narrow, if (showing) notice.measuredHeight else 0))
        if (top.measuredHeight != frame[0]) top.measure(exact(w), exact(frame[0]))
        if (content.visibility == VISIBLE) content.measure(exact(w), exact(frame[1]))
        if (empty.visibility == VISIBLE) empty.measure(exact(narrow), exact(frame[1]))
        if (side > 0) plus.measure(exact(frame[2]), exact(frame[2]))
        if (showing && notice.measuredHeight != frame[7]) notice.measure(exact(narrow), exact(frame[7]))
        setMeasuredDimension(w, h)
    }

    override fun onLayout(changed: Boolean, left: Int, topEdge: Int, right: Int, bottom: Int) {
        fun View.place(x: Int, y: Int) {
            if (visibility != GONE) layout(x, y, x + measuredWidth, y + measuredHeight)
        }
        top.place(0, 0)
        content.place(0, frame[0])
        empty.place((width - empty.measuredWidth) / 2, frame[0])
        plus.place(frame[3], frame[4])
        notice.place(frame[5], frame[6])
    }

    override fun onDetachedFromWindow() {
        popup.close()
        super.onDetachedFromWindow()
    }
}
