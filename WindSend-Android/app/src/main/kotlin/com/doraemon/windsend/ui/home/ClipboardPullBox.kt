package com.doraemon.windsend.ui.home

import com.doraemon.windsend.ui.rust.playRustMotion
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustRow
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import com.doraemon.windsend.ui.rust.RustRing
import com.doraemon.windsend.ui.rust.RustIcon
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile

private val TriggerDistance = 96.dp
private val SwappingDistance = 64.dp

@Composable
internal fun ClipboardPullBox(
    target: DeviceProfile,
    runningAction: HomeAction?,
    onSwap: () -> Unit,
    modifier: Modifier = Modifier,
    content: @Composable (Modifier, ClipboardPullGesture?) -> Unit,
) {
    PullBox(target.id, runningAction == null, runningAction == HomeAction.PULL_SWAP, onSwap, modifier,
        content) { gesture, busy ->
        ClipboardPullIndicator(target.name, gesture, busy)
    }
}

@Composable
internal fun HistoryPullBox(
    isRefreshing: Boolean,
    onRefresh: () -> Unit,
    modifier: Modifier,
    content: @Composable (Modifier, ClipboardPullGesture?) -> Unit,
) {
    val label = stringResource(R.string.history_refresh)
    val accessible = modifier.semantics {
        if (!isRefreshing) customActions = listOf(CustomAccessibilityAction(label) { onRefresh(); true })
    }
    PullBox(Unit, !isRefreshing, isRefreshing, onRefresh, accessible, content) { gesture, busy ->
        RustRing(
            modifier = Modifier.size(28.dp).graphicsLayer { translationY = (gesture.offsetPx - size.height) / 2f },
            progress = if (busy) null else { { gesture.progress } },
        )
    }
}

@Composable
private fun PullBox(
    identity: Any,
    enabled: Boolean,
    swapping: Boolean,
    onSwap: () -> Unit,
    modifier: Modifier,
    content: @Composable (Modifier, ClipboardPullGesture?) -> Unit,
    indicator: @Composable (ClipboardPullGesture, Boolean) -> Unit,
) {
    val triggerPx = with(LocalDensity.current) { TriggerDistance.toPx() }
    val swappingPx = with(LocalDensity.current) { SwappingDistance.toPx() }
    val haptics = LocalHapticFeedback.current
    val requestSwap by rememberUpdatedState(onSwap)
    val gesture = remember(identity, triggerPx, haptics) {
        ClipboardPullGesture(
            triggerPx = triggerPx,
            onArmed = { haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate) },
            onSwap = { requestSwap() },
        )
    }
    // A different peer or a busy device invalidates the original touch.
    DisposableEffect(gesture, enabled) {
        onDispose { gesture.cancel() }
    }
    val rebound = gesture.rebound
    LaunchedEffect(rebound, swapping) {
        val destination = if (swapping) swappingPx else 0f
        if (rebound != null && rebound.travelPx != destination) {
            playRustMotion(rebound.travelPx, destination, 21) { rebound.travelPx = it }
        }
    }

    RustBox(modifier.clipToBounds(), contentAlignment = Alignment.TopCenter) {
        val visible by remember(gesture) {
            derivedStateOf { gesture.offsetPx > 0f }
        }
        if (visible) {
            indicator(gesture, swapping || rebound?.submitted == true)
        }
        // Layer reads bypass composition and measurement for every drag sample.
        content(Modifier.fillMaxSize().graphicsLayer {
            translationY = gesture.offsetPx
        }, gesture.takeIf { enabled })
    }
}

@Composable
private fun ClipboardPullIndicator(
    peer: String,
    gesture: ClipboardPullGesture,
    submitted: Boolean,
) {
    val label = when {
        submitted -> R.string.home_pull_swapping
        gesture.armed -> R.string.home_pull_release
        else -> R.string.home_pull_swap
    }
    val tint = if (submitted || gesture.armed) MaterialTheme.colorScheme.primary
    else MaterialTheme.colorScheme.onSurfaceVariant
    RustRow(
        modifier = Modifier.padding(horizontal = 16.dp).graphicsLayer {
            val gap = gesture.offsetPx
            translationY = (gap - size.height) / 2f
            alpha = (gap / size.height).coerceIn(0f, 1f)
        },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        RustBox(contentAlignment = Alignment.Center) {
            if (submitted) {
                RustRing(Modifier.size(28.dp), color = tint, strokeWidth = 2.dp)
            } else {
                RustRing(
                    progress = { gesture.progress },
                    modifier = Modifier.size(28.dp),
                    color = tint,
                    strokeWidth = 2.dp,
                )
            }
            RustIcon(
                "sync_alt",
                contentDescription = null,
                modifier = Modifier.size(16.dp),
                tint = tint,
            )
        }
        RustText(
            text = stringResource(label, peer),
            style = MaterialTheme.typography.labelLarge,
            color = tint,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
