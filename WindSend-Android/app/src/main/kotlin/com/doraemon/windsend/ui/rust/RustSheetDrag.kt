package com.doraemon.windsend.ui.rust

import android.animation.ValueAnimator
import android.os.SystemClock
import android.view.MotionEvent
import android.view.VelocityTracker
import android.view.View
import android.view.ViewConfiguration

/** Intercept a downward pull only at the scroll origin. A cancelled or
 * superseded gesture cannot dismiss an in-progress transfer. */
internal class RustSheetDrag(private val target: View) {
    private val slop = ViewConfiguration.get(target.context).scaledTouchSlop
    private val dp = target.resources.displayMetrics.density
    private var tracker: VelocityTracker? = null
    private var origin = 0f
    private var last = 0f
    private var dragging = false
    private var started = 0L
    private var startOffset = 0f
    private val spring = object : Runnable {
        override fun run() {
            val elapsed = (SystemClock.uptimeMillis() - started).toFloat()
            target.translationY = RustUi.motion(14, startOffset, elapsed, 0f)
            if (target.translationY > 0f) target.postOnAnimation(this)
        }
    }

    fun reset() {
        tracker?.recycle()
        tracker = null
        dragging = false
        target.removeCallbacks(spring)
    }

    fun restore() {
        reset()
        started = SystemClock.uptimeMillis()
        startOffset = target.translationY
        if (startOffset > 0f && ValueAnimator.areAnimatorsEnabled()) target.postOnAnimation(spring)
        else target.translationY = 0f
    }

    fun dispatch(e: MotionEvent, dismiss: () -> Unit, child: (MotionEvent) -> Boolean): Boolean {
        if (e.actionMasked == MotionEvent.ACTION_DOWN) {
            if (e.x >= target.x && e.x < target.x + target.width && e.y >= target.y) {
                reset()
                tracker = VelocityTracker.obtain()
                origin = e.y
            }
        }
        val samples = tracker ?: return child(e)
        samples.addMovement(e)
        when (e.actionMasked) {
            MotionEvent.ACTION_MOVE -> {
                if (!dragging) {
                    if (target.canScrollVertically(-1)) origin = e.y
                    if (e.y - origin <= slop) return child(e)
                    val cancel = MotionEvent.obtain(e)
                    cancel.action = MotionEvent.ACTION_CANCEL
                    try { child(cancel) } finally { cancel.recycle() }
                    dragging = true
                    last = origin + slop
                }
                target.translationY = RustUi.motion(13, target.translationY, e.y - last, 0f)
                last = e.y
                return true
            }
            MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_UP -> {
                val consumed = dragging
                if (dragging && e.actionMasked == MotionEvent.ACTION_UP) {
                    samples.computeCurrentVelocity(1000)
                    if (RustUi.dismiss(target.translationY, samples.yVelocity, 96f * dp, 560f * dp)) {
                        reset()
                        dismiss()
                        return true
                    }
                }
                restore()
                if (consumed) return true
            }
        }
        return child(e)
    }
}
