package com.doraemon.windsend.ui.rust

import android.animation.ValueAnimator
import androidx.compose.animation.core.AnimationVector
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.FloatAnimationSpec
import androidx.compose.animation.core.TwoWayConverter
import androidx.compose.animation.core.VectorizedFloatAnimationSpec
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.foundation.lazy.LazyItemScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.Measurable
import androidx.compose.ui.layout.MeasureResult
import androidx.compose.ui.layout.MeasureScope
import androidx.compose.ui.node.LayoutModifierNode
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.invalidateMeasurement
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.constrainWidth
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.constrainHeight
import kotlinx.coroutines.flow.first

// Each effect owns its frame subscription. Cancellation leaves the last
// displayed sample in place, so a reversed animation starts at that point.
internal suspend fun playRustMotion(from: Float, to: Float, track: Int, update: (Float) -> Unit) {
    if (!ValueAnimator.areAnimatorsEnabled() || (from == to && track != 9)) {
        update(to)
        return
    }
    val start = withFrameNanos { it }
    do {
        val elapsed = withFrameNanos { it - start } / 1_000_000f
        val sample = RustUi.motion(track, from, elapsed, to)
        update(sample)
    } while (track == 9 || sample != to)
}

private class Committed<T>(var value: T)

// Keep at most one outgoing screen. A new query on the same screen keeps
// its state provider; a rapid Back reuses the still-mounted keyed screen.
@Composable
internal fun <T : Any> RustTransition(
    target: T,
    stateKey: (T) -> String,
    depth: ((T) -> Int)? = null,
    content: @Composable (T) -> Unit,
) {
    val committed = remember { Committed(target) }
    val id = stateKey(target)
    val exiting = remember(id) { mutableStateOf(committed.value.takeUnless { stateKey(it) == id }) }
    val previous = exiting.value
    SideEffect { committed.value = target }
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val direction = remember(id, rtl) {
        if (previous == null || depth == null) null
        else intArrayOf(depth(previous), depth(target), rtl.bit()).also { RustUi.place(5, 1f, it) }
    }
    RustBox {
        for (screen in listOfNotNull(previous, target)) key(stateKey(screen)) {
            val current = stateKey(screen) == id
            val progress = rustMotion(if (current) 1f else 0f, track = 11,
                initial = if (previous == null || !current) 1f else 0f)
            if (!current) LaunchedEffect(id) {
                snapshotFlow { progress.value }.first { it == 0f }
                exiting.value = null
            }
            if (current || progress.value > 0f) {
                RustBox(Modifier.inactiveDuringExit(current).graphicsLayer {
                    alpha = RustUi.motion(22, progress.value, 0f, 0f)
                    if (direction != null) {
                        translationX = RustUi.motion(23, progress.value, size.width,
                            direction[if (current) 0 else 1].toFloat())
                    }
                }) { content(screen) }
            }
        }
    }
}

internal enum class Reveal(val track: Int) { Fade(24), Expand(25), Notice(26), Sheet(27) }

@Composable
internal fun RustVisibility(
    visible: Boolean,
    modifier: Modifier = Modifier,
    effect: Reveal = Reveal.Fade,
    onHidden: (() -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    val p = rustMotion(if (visible) 1f else 0f, track = 18,
        initial = if (visible && effect != Reveal.Sheet) 1f else 0f)
    val hidden by rememberUpdatedState(onHidden)
    if (onHidden != null) LaunchedEffect(visible) {
        if (!visible) {
            snapshotFlow { p.value }.first { it == 0f }
            hidden?.invoke()
        }
    }
    if (!visible && p.value <= 0f) return
    val layout = if (effect != Reveal.Expand) Modifier else Modifier.clipToBounds().layout { child, limits ->
        val view = child.measure(limits)
        val height = RustUi.motion(effect.track, p.value, view.height.toFloat(), 0f).toInt()
        layout(view.width, limits.constrainHeight(height)) { view.place(0, 0) }
    }
    RustBox(modifier.inactiveDuringExit(visible).then(layout).graphicsLayer {
        alpha = p.value
        if (effect == Reveal.Notice || effect == Reveal.Sheet) {
            translationY = RustUi.motion(effect.track, p.value, size.height, 0f)
        }
    }) { content() }
}

internal fun Modifier.inactiveDuringExit(active: Boolean): Modifier =
    if (active) this else clearAndSetSemantics {}.onPreviewKeyEvent { true }.pointerInput(Unit) {
        awaitPointerEventScope {
            while (true) awaitPointerEvent(PointerEventPass.Initial).changes.forEach { it.consume() }
        }
    }

// AndroidX retains keyed offscreen items and supplies their start and end
// coordinates. Each coordinate and its velocity are sampled by the same
// native clock as the opacity, including after a reorder during a drag.
private fun duration() = RustUi.motion(28, 0f, 0f, 0f).toInt()

private object ItemTrack : FloatAnimationSpec {
    override fun getDurationNanos(initialValue: Float, targetValue: Float, initialVelocity: Float) =
        duration() * 1_000_000L

    override fun getValueFromNanos(playTimeNanos: Long, initialValue: Float, targetValue: Float, initialVelocity: Float) =
        RustUi.motion(32, initialValue, playTimeNanos / 1_000_000f, targetValue)

    override fun getVelocityFromNanos(playTimeNanos: Long, initialValue: Float, targetValue: Float, initialVelocity: Float) =
        RustUi.motion(33, initialValue, playTimeNanos / 1_000_000f, targetValue)
}

private class ItemMotion<T> : FiniteAnimationSpec<T> {
    override fun <V : AnimationVector> vectorize(converter: TwoWayConverter<T, V>) =
        VectorizedFloatAnimationSpec<V>(ItemTrack)
}

private val itemAlpha = ItemMotion<Float>()
private val itemPosition = ItemMotion<IntOffset>()
internal fun LazyItemScope.rustItemMotion() = Modifier.animateItem(
    fadeInSpec = itemAlpha, placementSpec = itemPosition, fadeOutSpec = itemAlpha,
)

internal fun Modifier.rustContentSize() = clipToBounds().then(ResizeElement)

private data object ResizeElement : ModifierNodeElement<ResizeNode>() {
    override fun create() = ResizeNode()
    override fun update(node: ResizeNode) = Unit
}

// Android supplies one measurement and a frame clock. Rust retains the
// displayed size, origin, destination and retarget/finish state in this buffer.
private class ResizeNode : Modifier.Node(), LayoutModifierNode {
    private val frame = intArrayOf(-1, -1, 0, 0, 0, 0, 0, 0, 0)
    private var job: Job? = null
    private var elapsed = 0f

    override fun MeasureScope.measure(measurable: Measurable, constraints: Constraints): MeasureResult {
        val child = measurable.measure(constraints)
        frame[6] = child.width
        frame[7] = child.height
        RustUi.place(14, if (ValueAnimator.areAnimatorsEnabled()) elapsed else -1f, frame)
        if (frame[8] == 2) {
            job?.cancel()
            elapsed = 0f
            job = coroutineScope.launch {
                val start = withFrameNanos { it }
                val limit = duration()
                while (frame[8] != 0 && elapsed < limit) {
                    elapsed = withFrameNanos { it - start } / 1_000_000f
                    invalidateMeasurement()
                }
            }
        }
        return layout(constraints.constrainWidth(frame[0]), constraints.constrainHeight(frame[1])) {
            child.placeRelative(0, 0)
        }
    }

    override fun onReset() = reset()
    override fun onDetach() = reset()

    private fun reset() {
        job?.cancel()
        frame[0] = -1
        frame[8] = 0
        elapsed = 0f
    }
}

internal suspend fun LazyListState.rustScrollToStart() {
    fun plan(): IntArray {
        val info = layoutInfo
        val items = info.visibleItemsInfo
        val p = intArrayOf(firstVisibleItemIndex, firstVisibleItemScrollOffset,
            items.sumOf { it.size }, items.size, info.mainAxisItemSpacing,
            if (ValueAnimator.areAnimatorsEnabled()) 1 else 0)
        RustUi.place(25, 0f, p)
        return p
    }
    val snap = plan()[0]
    if (snap >= 0) scrollToItem(snap)
    if (snap == 0) return
    scroll {
        val distance = plan()[1]
        var last = 0f
        playRustMotion(0f, distance.toFloat(), 21) { value ->
            scrollBy(last - value)
            last = value
        }
    }
    if (plan()[2] != 0) scrollToItem(0)
}
