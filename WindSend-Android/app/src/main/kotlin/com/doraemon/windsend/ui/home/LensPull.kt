package com.doraemon.windsend.ui.home

import android.os.Build
import android.view.HapticFeedbackConstants
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.*
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventType
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.playRustMotion

private class PullConnection(threshold: Float, haptic: () -> Unit, submit: () -> Unit) : NestedScrollConnection {
    private val gesture = ClipboardPullGesture(threshold, haptic, submit)
    private var tracking = false
    private var consumeFling = false
    var rebound by mutableStateOf(gesture.rebound)
        private set
    var gap by mutableFloatStateOf(0f)
        private set
    var progress by mutableFloatStateOf(0f)
        private set
    var armed by mutableStateOf(false)
        private set

    init {
        gesture.changed = {
            rebound = gesture.rebound
            gap = gesture.offsetPx
            progress = gesture.progress
            armed = gesture.armed
        }
    }

    fun down() {
        consumeFling = false
        tracking = true
        gesture.down()
    }

    fun cancel() {
        if (!tracking) return
        tracking = false
        gesture.cancel()
    }

    fun release() {
        if (!tracking) return
        tracking = false
        // The matching finger-up is the only authorization. A zero-velocity
        // fling can also follow cancellation or an accessibility scroll.
        gesture.up()
        consumeFling = gesture.fling()
    }

    override fun onPreScroll(available: Offset, source: NestedScrollSource): Offset =
        if (tracking && source == NestedScrollSource.UserInput && available.y < 0f)
            Offset(0f, gesture.dragNative(available.y, before = true)) else Offset.Zero

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset =
        if (tracking && source == NestedScrollSource.UserInput && available.y > 0f)
            Offset(0f, gesture.dragNative(available.y, before = false)) else Offset.Zero

    override suspend fun onPreFling(available: Velocity): Velocity {
        if (!consumeFling) return Velocity.Zero
        consumeFling = false
        return Velocity(0f, available.y)
    }

    suspend fun settle(spring: ClipboardPullGesture.Rebound, destination: Float) {
        playRustMotion(spring.travelPx, destination, 21) { px ->
            if (gesture.rebound === spring) {
                spring.travelPx = px
                gap = gesture.offsetPx
                progress = spring.progress
            }
        }
    }
}

@Composable
internal fun LensPull(
    target: DeviceProfile?,
    enabled: Boolean,
    busy: Boolean,
    onSwap: () -> Unit,
    content: @Composable () -> Unit,
) {
    val recipient by rememberUpdatedState(target?.takeIf { enabled && !busy })
    val swap by rememberUpdatedState(onSwap)
    val host = if (target == null || LocalInspectionMode.current) null else {
        val view = LocalView.current
        val resources = LocalResources.current
        val colors = MaterialTheme.colorScheme
        val feed = remember(view, resources, colors) { NativeFeed(view.context, resources, colors) }
        val input = remember(target, feed) {
            PullConnection(feed.size(40).toFloat(), {
                view.performHapticFeedback(if (Build.VERSION.SDK_INT >= 34)
                    HapticFeedbackConstants.GESTURE_THRESHOLD_ACTIVATE else HapticFeedbackConstants.CLOCK_TICK)
            }) { if (recipient == target) swap() }
        }
        val spring = input.rebound
        LaunchedEffect(input, spring, busy) {
            if (spring != null) input.settle(spring, if (busy) feed.size(41).toFloat() else 0f)
        }
        input
    }
    val drag = if (host == null || !enabled || busy) Modifier else
        Modifier.nestedScroll(host).pointerInput(host) {
            awaitEachGesture {
                val down = awaitFirstDown(pass = PointerEventPass.Initial)
                if (down.type != PointerType.Touch || currentEvent.changes.size != 1) return@awaitEachGesture
                host.down()
                try {
                    while (true) {
                        // Observe only. The scrolling Column owns touch slop, clicks and travel.
                        val event = awaitPointerEvent(PointerEventPass.Initial)
                        val touch = event.changes.singleOrNull() ?: break
                        if (touch.id != down.id || touch.isConsumed) break
                        if (!touch.pressed) {
                            if (event.type == PointerEventType.Release) host.release()
                            break
                        }
                    }
                } finally {
                    host.cancel()
                }
            }
        }
    Box(Modifier.fillMaxSize().clipToBounds().then(drag)) {
        if (host != null && target != null) PullHint(host, target.name, busy)
        Box(Modifier.fillMaxSize().then(if (host == null) Modifier else Modifier.graphicsLayer {
            translationY = host.gap
        })) { content() }
    }
}

@Composable
private fun PullHint(host: PullConnection, name: String, busy: Boolean) {
    val shown by remember(host) { derivedStateOf { host.gap > 0f } }
    if (!shown) return
    val sending = busy || host.rebound?.submitted == true
    val color = if (sending || host.armed) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant
    val label = when {
        sending -> R.string.home_pull_swapping
        host.armed -> R.string.home_pull_release
        else -> R.string.home_pull_swap
    }
    Row(
        Modifier.fillMaxWidth().graphicsLayer {
            translationY = (host.gap - size.height) / 2f
            alpha = (host.gap / size.height.coerceAtLeast(1f)).coerceIn(0f, 1f)
        }.padding(horizontal = 16.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (sending) CircularProgressIndicator(modifier = Modifier.size(20.dp), color = color, strokeWidth = 2.dp)
        else CircularProgressIndicator(progress = { host.progress }, modifier = Modifier.size(20.dp), color = color, strokeWidth = 2.dp)
        Text(stringResource(label, name), color = color, style = MaterialTheme.typography.labelLarge,
            maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}
