package com.doraemon.windsend.ui.rust

import androidx.compose.foundation.verticalScroll
import android.animation.ValueAnimator
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.gestures.FlingBehavior
import androidx.compose.foundation.gestures.ScrollScope
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

// The platform supplies frame timestamps and reports the travel accepted
// by the viewport. Rust returns the residual speed for the nested parent.
internal object RustFling : FlingBehavior {
    override suspend fun ScrollScope.performFling(initialVelocity: Float): Float {
        if (!ValueAnimator.areAnimatorsEnabled()) return 0f
        val frame = intArrayOf(initialVelocity.toBits(), 0, 0, 0)
        RustUi.place(24, 0f, frame)
        if (frame[3] == 0) return 0f
        var last = withFrameNanos { it }
        while (frame[3] != 0) {
            val now = withFrameNanos { it }
            RustUi.place(24, (now - last) * 1e-9f, frame)
            last = now
            if (frame[3] == 2) RustUi.place(24, scrollBy(Float.fromBits(frame[1])), frame)
        }
        return Float.fromBits(frame[0])
    }
}

internal fun Modifier.rustScroll(state: ScrollState) = verticalScroll(state, flingBehavior = RustFling)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun RustTopBar(
    title: @Composable () -> Unit,
    windowInsets: WindowInsets = TopAppBarDefaults.windowInsets,
    expandedHeight: Dp = 64.dp,
    colors: TopAppBarColors = TopAppBarDefaults.topAppBarColors(),
    navigationIcon: @Composable () -> Unit = {},
    actions: @Composable RustStackScope.() -> Unit = {},
) {
    RustRow(
        Modifier.fillMaxWidth().rustChrome(Chrome.Toolbar, fill = colors.containerColor)
            .windowInsetsPadding(windowInsets).heightIn(min = expandedHeight).padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        CompositionLocalProvider(LocalContentColor provides colors.navigationIconContentColor) { navigationIcon() }
        RustBox(Modifier.weight(1f).padding(start = 8.dp)) {
            CompositionLocalProvider(LocalContentColor provides colors.titleContentColor) {
                ProvideTextStyle(MaterialTheme.typography.titleLarge, content = title)
            }
        }
        CompositionLocalProvider(LocalContentColor provides colors.actionIconContentColor) {
            RustRow(verticalAlignment = Alignment.CenterVertically, content = actions)
        }
    }
}
