package com.doraemon.windsend.ui.rust

import android.animation.ValueAnimator
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.gestures.FlingBehavior
import androidx.compose.foundation.gestures.ScrollScope
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.verticalScroll as hostScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog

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

internal fun Modifier.rustScroll(state: ScrollState) = hostScroll(state, flingBehavior = RustFling)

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

@Composable
private fun contentMetrics(supporting: Boolean = false, dialog: Boolean = false): IntArray {
    val window = LocalWindowInfo.current.containerDpSize
    val scale = LocalDensity.current.fontScale
    val density = LocalDensity.current
    val inset = if (dialog) WindowInsets.ime.getBottom(density) / density.density else 0f
    val height = (window.height.value - inset).toInt()
    return remember(window, height, scale, supporting) {
        intArrayOf(window.width.value.toInt(), height, supporting.bit(), 0, 0, 0, 0, 0, 0)
            .also { RustUi.place(18, scale, it) }
    }
}

@Composable
internal fun RustDialog(
    onDismissRequest: () -> Unit,
    confirmButton: @Composable () -> Unit,
    dismissButton: (@Composable () -> Unit)? = null,
    title: (@Composable () -> Unit)? = null,
    text: @Composable () -> Unit,
) {
    val pane = stringResource(androidx.compose.material3.R.string.m3c_dialog)
    Dialog(onDismissRequest = onDismissRequest) {
        // A single viewport per dialog. On small screens scroll the entire
        // column so that a tall title or wrapped actions cannot hide the editor.
        val m = contentMetrics(dialog = true)
        val scroll = Modifier.rustScroll(rememberScrollState())
        val colors = MaterialTheme.colorScheme
        val enter = rustMotion(1f, initial = 0f)
        RustColumn(
            Modifier.fillMaxWidth().semantics { paneTitle = pane }.graphicsLayer {
                alpha = enter.value
                scaleX = RustUi.motion(31, enter.value, 0f, 0f)
                scaleY = scaleX
            }.rustChrome(Chrome.Dialog, fill = colors.surfaceContainerHigh).padding(m[0].dp)
                .then(if (m[8] != 0) scroll else Modifier),
            verticalArrangement = Arrangement.spacedBy(m[1].dp),
        ) {
            if (title != null) {
                CompositionLocalProvider(LocalContentColor provides colors.onSurface) {
                    ProvideTextStyle(MaterialTheme.typography.headlineSmall, content = title)
                }
            }
            RustBox(Modifier.fillMaxWidth().weight(1f, fill = false).then(if (m[8] == 0) scroll else Modifier)) {
                CompositionLocalProvider(LocalContentColor provides colors.onSurfaceVariant) {
                    ProvideTextStyle(MaterialTheme.typography.bodyMedium, content = text)
                }
            }
            RustFlowRow(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(m[2].dp), end = true,
                verticalArrangement = Arrangement.spacedBy(m[2].dp),
            ) {
                dismissButton?.invoke()
                confirmButton()
            }
        }
    }
}

@Composable
internal fun RustListItem(
    headlineContent: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    supportingContent: (@Composable () -> Unit)? = null,
    leadingContent: (@Composable () -> Unit)? = null,
    trailingContent: (@Composable () -> Unit)? = null,
    colors: ListItemColors = ListItemDefaults.colors(),
) {
    val m = contentMetrics(supportingContent != null)
    RustRow(
        modifier.fillMaxWidth().heightIn(min = m[3].dp)
            .rustChrome(Chrome.Card, fill = colors.containerColor).padding(horizontal = m[4].dp, vertical = m[5].dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(m[6].dp),
    ) {
        if (leadingContent != null) CompositionLocalProvider(LocalContentColor provides colors.leadingIconColor) {
            leadingContent()
        }
        RustColumn(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(m[7].dp)) {
            CompositionLocalProvider(LocalContentColor provides colors.headlineColor) {
                ProvideTextStyle(MaterialTheme.typography.bodyLarge, content = headlineContent)
            }
            if (supportingContent != null) CompositionLocalProvider(LocalContentColor provides colors.supportingTextColor) {
                ProvideTextStyle(MaterialTheme.typography.bodyMedium, content = supportingContent)
            }
        }
        if (trailingContent != null) CompositionLocalProvider(LocalContentColor provides colors.trailingIconColor) {
            trailingContent()
        }
    }
}
