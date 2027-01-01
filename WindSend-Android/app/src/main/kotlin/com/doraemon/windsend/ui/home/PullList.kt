package com.doraemon.windsend.ui.home

import android.content.Context
import android.graphics.drawable.ColorDrawable
import android.view.MotionEvent
import android.view.ViewConfiguration
import android.widget.ListView
import kotlin.math.roundToInt

/** System list owns scrolling, focus and taps. Yield to the shared Rust
 * gesture only after a single finger moves down past slop at the top. */
internal abstract class PullList(context: Context) : ListView(context) {
    protected var active = false
        private set
    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private var pull: ClipboardPullGesture? = null
    private var origin = 0f
    private var tracking = false
    private var dragging = false

    init {
        setItemsCanFocus(true)
        divider = ColorDrawable(0)
        clipToPadding = false
        isSaveEnabled = false
    }

    protected fun bindPull(gesture: ClipboardPullGesture?, visible: Boolean) {
        if (pull !== gesture || !visible) cancelPull()
        pull = gesture.takeIf { visible }
        active = visible
        importantForAccessibility = if (active) IMPORTANT_FOR_ACCESSIBILITY_AUTO
            else IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
    }

    override fun onDetachedFromWindow() {
        cancelPull()
        super.onDetachedFromWindow()
    }

    private fun cancelPull() {
        if (tracking) pull?.cancel()
        tracking = false
        dragging = false
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (!active) return true
        val gesture = pull ?: return super.dispatchTouchEvent(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                tracking = true
                dragging = false
                origin = event.rawY
                gesture.down()
            }
            MotionEvent.ACTION_MOVE -> if (tracking) {
                if (!dragging && canScrollVertically(-1)) origin = event.rawY
                val delta = event.rawY - origin
                if (!dragging && delta > slop) {
                    val cancel = MotionEvent.obtain(event)
                    cancel.action = MotionEvent.ACTION_CANCEL
                    super.dispatchTouchEvent(cancel)
                    cancel.recycle()
                    dragging = true
                }
                if (dragging) {
                    // After reversal, only motion at the list edge may arm a swap.
                    if (canScrollVertically(-1)) scrollListBy((-delta).roundToInt())
                    else {
                        val consumed = gesture.dragNative(delta)
                        if (delta < consumed) scrollListBy((consumed - delta).roundToInt())
                    }
                    origin = event.rawY
                    return true
                }
            }
            MotionEvent.ACTION_UP -> if (tracking) {
                tracking = false
                if (dragging) {
                    dragging = false
                    gesture.releaseNative()
                    return true
                }
                gesture.cancel()
            }
            MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_POINTER_DOWN -> cancelPull()
        }
        return super.dispatchTouchEvent(event)
    }
}
