package com.doraemon.windsend.ui.home

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.unit.Velocity
import com.doraemon.windsend.ui.rust.RustUi

/**
 * Let the list own touch slop, clicks and scrolling. Only the unconsumed drag at its top
 * belongs to the clipboard. A fling alone must never authorize a clipboard write.
 */
internal class ClipboardPullGesture(
    private val triggerPx: Float,
    private val onArmed: () -> Unit,
    private val onSwap: () -> Unit,
) : NestedScrollConnection {

    // Only the spring writes this object. Once a drag takes over, late animation frames
    // can no longer move the list under the finger.
    class Rebound(startPx: Float, val submitted: Boolean, startProgress: Float) {
        var travelPx by mutableFloatStateOf(startPx)
        private val progressPerPx = if (startPx > 0f) startProgress / startPx else 0f
        val progress: Float get() = (travelPx * progressPerPx).coerceIn(0f, 1f)
    }

    var rebound by mutableStateOf<Rebound?>(Rebound(0f, false, 0f))
        private set
    private val state = floatArrayOf(0f, 0f, 0f, 0f, triggerPx, 0f, 0f, 0f)
    private var travel by mutableFloatStateOf(0f)
    private var fraction by mutableFloatStateOf(0f)
    var armed by mutableStateOf(false)
        private set

    val progress: Float get() = rebound?.progress ?: fraction
    val offsetPx: Float get() = RustUi.motion(4, rebound?.travelPx ?: travel, 0f, triggerPx)

    fun down() { dispatch(DOWN) }
    fun up() { dispatch(UP) }
    fun cancel() { dispatch(CANCEL) }

    // ListView does not dispatch a fling after a slow pull. Commit on its
    // matched finger-up only, through the same Rust release gate.
    fun dragNative(delta: Float): Float {
        dispatch(if (delta < 0f) PRE_SCROLL else POST_SCROLL, delta)
        return state[6]
    }
    fun releaseNative() {
        up()
        dispatch(FLING)
    }

    override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset =
        consume(PRE_SCROLL, available, source)

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset =
        consume(POST_SCROLL, available, source)

    private fun consume(event: Int, available: Offset, source: NestedScrollSource): Offset {
        if (source != NestedScrollSource.UserInput) return Offset.Zero
        dispatch(event, available.y)
        return Offset(0f, state[6])
    }

    override suspend fun onPreFling(available: Velocity): Velocity =
        if (dispatch(FLING) and CONSUME_FLING != 0) Velocity(0f, available.y) else Velocity.Zero

    private fun dispatch(event: Int, delta: Float = 0f): Int {
        state[5] = rebound?.travelPx ?: -1f
        val effects = RustUi.pull(event, delta, state)
        travel = state[1]
        fraction = state[7]
        armed = state[3] != 0f
        if (effects and DRAGGED != 0) rebound = null
        if (effects and HAPTIC != 0) onArmed()
        val submitted = effects and SUBMIT != 0
        if (effects and REBOUND != 0) rebound = Rebound(travel, submitted, fraction)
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
