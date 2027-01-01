package com.doraemon.windsend.ui.home

import com.doraemon.windsend.ui.rust.RustUi

/**
 * Let the list own touch slop, clicks and scrolling. Only the unconsumed drag at its top
 * belongs to the clipboard. A fling alone must never authorize a clipboard write.
 */
internal class ClipboardPullGesture(
    private val triggerPx: Float,
    private val onArmed: () -> Unit,
    private val onSwap: () -> Unit,
) {

    // Only the spring writes this object. Once a drag takes over, late animation frames
    // can no longer move the list under the finger.
    class Rebound(startPx: Float, val submitted: Boolean, startProgress: Float) {
        var travelPx = startPx
        private val progressPerPx = if (startPx > 0f) startProgress / startPx else 0f
        val progress: Float get() = (travelPx * progressPerPx).coerceIn(0f, 1f)
    }

    var rebound: Rebound? = Rebound(0f, false, 0f)
        private set
    private val state = floatArrayOf(0f, 0f, 0f, 0f, triggerPx, 0f, 0f, 0f)
    private var travel = 0f
    private var fraction = 0f
    var armed = false
        private set

    var changed: (() -> Unit)? = null
    val progress: Float get() = rebound?.progress ?: fraction
    val offsetPx: Float get() = rebound?.let { RustUi.motion(4, it.travelPx, 0f, triggerPx) } ?: state[5]

    fun down() { dispatch(DOWN) }
    fun up() { dispatch(UP) }
    fun cancel() { dispatch(CANCEL) }

    // ListView does not dispatch a fling after a slow pull. Commit on its
    // matched finger-up only, through the same Rust release gate.
    fun dragNative(delta: Float, before: Boolean = delta < 0f, direct: Boolean = true): Float {
        if (!direct) return 0f
        dispatch(if (before) PRE_SCROLL else POST_SCROLL, delta)
        return state[6]
    }
    fun releaseNative() {
        up()
        fling()
    }

    fun fling() = dispatch(FLING) and CONSUME_FLING != 0

    private fun dispatch(event: Int, delta: Float = 0f): Int {
        val offset = state[5]
        state[5] = rebound?.travelPx ?: -1f
        val effects = RustUi.pull(event, delta, state)
        if (effects and DRAGGED == 0) state[5] = offset
        travel = state[1]
        fraction = state[7]
        armed = state[3] != 0f
        if (effects and DRAGGED != 0) rebound = null
        if (effects and HAPTIC != 0) onArmed()
        val submitted = effects and SUBMIT != 0
        if (effects and REBOUND != 0) rebound = Rebound(travel, submitted, fraction)
        if (effects and (DRAGGED or REBOUND) != 0) changed?.invoke()
        if (submitted) onSwap()
        return effects
    }

    private companion object {
        const val DOWN = 1
        const val UP = 2
        const val CANCEL = 3
        const val PRE_SCROLL = 4
        const val POST_SCROLL = 5
        const val FLING = 6
        const val DRAGGED = 1
        const val HAPTIC = 2
        const val REBOUND = 4
        const val SUBMIT = 8
        const val CONSUME_FLING = 16
    }
}
