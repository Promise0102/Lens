package com.doraemon.windsend.ui.rust

import android.animation.ValueAnimator
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.fillMaxSize
import kotlin.math.abs
import kotlin.math.roundToInt
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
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

private class Committed<T>(var value: T, var slide: TabSlide<T>? = null)

// Translate the whole strip together. If a tap interrupts a slide, start from
// the visible fractions of the two pages instead of jumping to either end.
private class TabSlide<T>(val pages: Map<T, Float>, val distance: Float) {
    val travel = Animatable(0f)
}

private fun <T : Any> nextSlide(
    last: Committed<T>, target: T, key: (T) -> String, tabIndex: ((T) -> Int?)?,
): TabSlide<T>? {
    val from = tabIndex?.invoke(last.value) ?: return null
    val to = tabIndex(target) ?: return null
    if (from == to) return null
    val old = last.slide
    val pages = linkedMapOf<T, Float>()
    if (old != null) {
        val travel = old.travel.value
        for ((page, start) in old.pages) {
            val offset = start - travel
            if (abs(offset) < 1f) pages[if (key(page) == key(last.value)) last.value else page] = offset
        }
    }
    if (pages.isEmpty()) pages[last.value] = 0f
    val returning = pages.keys.firstOrNull { key(it) == key(target) }
    val distance = returning?.let(pages::remove)
        ?: if (to > from) pages.values.max() + 1f else pages.values.min() - 1f
    pages[target] = distance
    return TabSlide(pages, distance)
}

// Keep one outgoing screen for ordinary navigation. Interrupted three-tab
// gestures can briefly retain both visible pages until the new one slides in.
@Composable
internal fun <T : Any> RustTransition(
    target: T,
    stateKey: (T) -> String,
    depth: ((T) -> Int)? = null,
    tabIndex: ((T) -> Int?)? = null,
    content: @Composable (T) -> Unit,
) {
    val committed = remember { Committed(target) }
    val id = stateKey(target)
    val exiting = remember(id) { mutableStateOf(committed.value.takeUnless { stateKey(it) == id }) }
    val previous = exiting.value
    var motion by remember(id) { mutableStateOf(nextSlide(committed, target, stateKey, tabIndex)) }
    val slide = motion
    SideEffect {
        committed.value = target
        committed.slide = slide
    }
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val direction = remember(id, rtl) {
        if (previous == null || depth == null || slide != null) null
        else intArrayOf(depth(previous), depth(target), rtl.bit()).also { RustUi.place(5, 1f, it) }
    }
    if (slide != null) LaunchedEffect(slide) {
        slide.travel.animateTo(slide.distance, tween(280))
        motion = null
        exiting.value = null
    }
    val pages = slide?.pages ?: listOfNotNull(previous, target).associateWith { 0f }
    RustBox(Modifier.clipToBounds()) {
        for ((page, start) in pages) key(stateKey(page)) {
            val current = stateKey(page) == id
            val layer = if (slide != null) {
                Modifier.fillMaxSize().graphicsLayer {
                    val dx = (start - slide.travel.value) * size.width
                    translationX = (if (rtl) -dx else dx).roundToInt().toFloat()
                }
            } else {
                val progress = rustMotion(if (current) 1f else 0f, track = 11,
                    initial = if (previous == null || !current) 1f else 0f)
                if (!current) LaunchedEffect(id) {
                    snapshotFlow { progress.value }.first { it == 0f }
                    exiting.value = null
                }
                Modifier.graphicsLayer {
                    alpha = RustUi.motion(22, progress.value, 0f, 0f)
                    if (direction != null) {
                        translationX = RustUi.motion(23, progress.value, size.width,
                            direction[if (current) 0 else 1].toFloat())
                    }
                }
            }
            RustBox(Modifier.inactiveDuringExit(current).then(layer)) {
                // An incoming request may have been consumed without changing the page key.
                content(if (current) target else page)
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
