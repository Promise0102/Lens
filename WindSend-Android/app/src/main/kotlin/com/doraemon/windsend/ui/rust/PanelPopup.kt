package com.doraemon.windsend.ui.rust

import android.graphics.drawable.ColorDrawable
import android.view.Gravity
import android.view.View
import android.view.View.MeasureSpec
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.PopupWindow
import android.widget.ScrollView
import androidx.core.view.ViewCompat
import com.doraemon.windsend.R

/** Focusable anchored menus share panel rendering, keyboard access, and
 * scrolling when accessibility text or split-screen bounds limit height. */
internal class PanelPopup(private val feed: NativeFeed, private val anchor: View) {
    private val menu = PanelView(anchor.context).apply {
        ViewCompat.setAccessibilityPaneTitle(this, feed.res.getString(R.string.home_more_options))
    }
    private val popup = PopupWindow(ScrollView(anchor.context).apply {
        addView(menu, MATCH_PARENT, WRAP_CONTENT)
        layoutDirection = feed.res.configuration.layoutDirection
    }, WRAP_CONTENT, WRAP_CONTENT, true).apply {
        isOutsideTouchable = true
        setBackgroundDrawable(ColorDrawable(0))
        elevation = feed.size(11).toFloat()
    }
    private var current: Any? = null

    fun close() {
        current = null
        popup.setOnDismissListener(null)
        popup.dismiss()
    }

    fun bind(owner: Any?, kind: String, width: Int, actions: List<UiAction>,
             fields: List<String> = emptyList(), dismiss: () -> Unit) {
        if (owner == null) return close()
        if (owner != current) {
            close()
            current = owner
            menu.owner((menu.tag as? Long ?: 0L) + 1L)
        }
        menu.render(feed.style, kind, actions = actions, fields = fields)
        if (popup.isShowing || !anchor.isAttachedToWindow) return
        val span = minOf(anchor.width, feed.px(width))
        val space = popup.getMaxAvailableHeight(anchor)
        if (space <= 0 || span <= 0) return
        popup.contentView.measure(MeasureSpec.makeMeasureSpec(span, MeasureSpec.EXACTLY),
            MeasureSpec.makeMeasureSpec(space, MeasureSpec.AT_MOST))
        popup.width = span
        popup.height = popup.contentView.measuredHeight
        popup.setOnDismissListener {
            current = null
            dismiss()
        }
        popup.showAsDropDown(anchor, 0, 0, Gravity.END)
    }
}
