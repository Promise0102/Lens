package com.doraemon.windsend.ui.home

import android.animation.ValueAnimator
import android.os.Build
import android.os.SystemClock
import android.text.TextUtils
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.widget.FrameLayout
import android.widget.LinearLayout
import androidx.core.view.ViewCompat
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.RustUi

/** The real list remains the touch and keyboard target. No relayout during
 * a drag. A single native sample drives both the ring and the rebound. */
internal class PullHost<T : PullList>(private val feed: NativeFeed, val list: T) : FrameLayout(feed.context) {
    private val indicator = LinearLayout(context).apply { gravity = Gravity.CENTER_VERTICAL }
    private val ring = feed.Spinner()
    private val art = feed.Art()
    private val label = feed.text(8).apply {
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
    }
    private var callback: (() -> Unit)? = null
    private var target: Any? = null
    private var refreshing = false
    private var requestId = -1
    private var gesture: ClipboardPullGesture? = null
    private var spring: ClipboardPullGesture.Rebound? = null
    private var to = 0f
    private var started = 0L
    private val frame = FloatArray(8)
    private val sample = object : Runnable {
        override fun run() {
            val current = spring ?: return
            if (gesture?.rebound !== current) return
            val time = if (ValueAnimator.areAnimatorsEnabled()) (SystemClock.uptimeMillis() - started).toFloat()
                else -1f
            RustUi.pull(7, time, frame)
            current.travelPx = frame[5]
            drawOffset(frame[6], current.progress, current.submitted || refreshing)
            if (current.travelPx != to) postOnAnimation(this)
        }
    }

    init {
        val icon = FrameLayout(context)
        icon.addView(ring)
        icon.addView(art)
        val size = feed.size(14)
        indicator.addView(icon, size, size)
        indicator.addView(label, LinearLayout.LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT)
            .apply { marginStart = feed.size(17) })
        indicator.visibility = INVISIBLE
        addView(indicator, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT, Gravity.TOP or Gravity.CENTER_HORIZONTAL))
        addView(list, LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT)
    }

    fun bind(owner: Any?, enabled: Boolean, busy: Boolean, submit: () -> Unit): ClipboardPullGesture? {
        if (owner != target) {
            reset()
            target = owner
            val home = owner is DeviceProfile
            art.visibility = if (home) VISIBLE else GONE
            label.visibility = art.visibility
            if (owner != null) {
                gesture = ClipboardPullGesture(feed.size(40).toFloat(), {
                    performHapticFeedback(if (Build.VERSION.SDK_INT >= 34)
                        HapticFeedbackConstants.GESTURE_THRESHOLD_ACTIVATE else HapticFeedbackConstants.CLOCK_TICK)
                }, { callback?.invoke() }).also { it.changed = ::update }
            }
        }
        callback = submit.takeIf { enabled && owner != null }
        if (owner == Unit && enabled && requestId == -1) {
            requestId = ViewCompat.addAccessibilityAction(list, feed.res.getString(R.string.history_refresh)) { _, _ ->
                val action = callback ?: return@addAccessibilityAction false
                if (target != Unit || !isAttachedToWindow) return@addAccessibilityAction false
                action()
                true
            }
        } else if ((!enabled || owner != Unit) && requestId != -1) {
            ViewCompat.removeAccessibilityAction(list, requestId)
            requestId = -1
        }
        if (refreshing != busy) {
            refreshing = busy
            update()
        }
        return gesture.takeIf { enabled }
    }

    private fun update() {
        val input = gesture ?: return
        val current = input.rebound
        val destination = if (refreshing) feed.size(41).toFloat() else 0f
        if (current == null) {
            removeCallbacks(sample)
            spring = null
            drawOffset(input.offsetPx, input.progress, false)
        } else if (spring !== current || to != destination) {
            removeCallbacks(sample)
            spring = current
            to = destination
            frame[0] = current.travelPx
            frame[1] = to
            frame[4] = feed.size(40).toFloat()
            started = SystemClock.uptimeMillis()
            sample.run()
        }
    }

    private var lastLabel = 0
    private fun drawOffset(gap: Float, fraction: Float, busy: Boolean) {
        list.translationY = gap
        indicator.visibility = if (gap > 0f) VISIBLE else INVISIBLE
        if (gap <= 0f) return
        val h = indicator.height.coerceAtLeast(feed.size(14)).toFloat()
        indicator.translationY = (gap - h) / 2f
        indicator.alpha = (gap / h).coerceIn(0f, 1f)
        val armed = gesture?.armed == true
        val tint = if (armed || busy || target == Unit) feed.accent else feed.muted
        ring.progress = if (busy) -1f else fraction
        ring.tint = tint
        ring.invalidate()
        val peer = target as? DeviceProfile ?: return
        val id = when {
            busy -> R.string.home_pull_swapping
            armed -> R.string.home_pull_release
            else -> R.string.home_pull_swap
        }
        if (id != lastLabel) {
            lastLabel = id
            art.bind("sync_alt", tint, feed.size(34))
            label.setTextColor(tint)
            label.text = feed.res.getString(id, peer.name)
        }
    }

    private fun reset() {
        callback = null
        gesture?.changed = null
        gesture?.cancel()
        gesture = null
        target = null
        lastLabel = 0
        refreshing = false
        removeCallbacks(sample)
        spring = null
        drawOffset(0f, 0f, false)
    }

    override fun onDetachedFromWindow() {
        removeCallbacks(sample)
        super.onDetachedFromWindow()
    }

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        spring = null
        update()
    }
}
