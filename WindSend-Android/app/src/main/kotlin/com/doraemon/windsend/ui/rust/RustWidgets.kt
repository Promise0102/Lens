package com.doraemon.windsend.ui.rust

import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.input.key.*
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.SubcomposeLayout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.*
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties

// Android measures text and supplies insets. Rust returns the content padding,
// placement and transition pivot in the same buffer, without passing labels.
private enum class Slot { Bar, Action, Feedback, Body }

@Composable
internal fun RustScaffold(
    topBar: @Composable () -> Unit,
    snackbarHost: @Composable () -> Unit = {},
    floatingActionButton: @Composable () -> Unit = {},
    contentWindowInsets: WindowInsets = ScaffoldDefaults.contentWindowInsets,
    content: @Composable (PaddingValues) -> Unit,
) {
    if (LocalInspectionMode.current) {
        Scaffold(topBar = topBar, snackbarHost = snackbarHost, floatingActionButton = floatingActionButton,
            contentWindowInsets = contentWindowInsets, content = content)
        return
    }
    var insets by remember(contentWindowInsets) { mutableStateOf(contentWindowInsets) }
    val background = MaterialTheme.colorScheme.background
    RustSurface(
        modifier = Modifier.onConsumedWindowInsetsChanged { insets = contentWindowInsets.exclude(it) },
        color = Color.Transparent,
        contentColor = contentColorFor(background),
    ) {
        SubcomposeLayout(Modifier.rustChrome(Chrome.Page, fill = background)) { bounds ->
            val w = bounds.maxWidth
            val h = bounds.maxHeight
            val loose = bounds.copy(minWidth = 0, minHeight = 0)
            val left = insets.getLeft(this, layoutDirection)
            val right = insets.getRight(this, layoutDirection)
            val bottom = insets.getBottom(this)
            val overlay = loose.offset(horizontal = -left - right, vertical = -bottom)
            val bar = subcompose(Slot.Bar) { RustBox { topBar() } }.single().measure(loose)
            val fab = subcompose(Slot.Action) { RustBox { floatingActionButton() } }.single().measure(overlay)
            val snack = subcompose(Slot.Feedback) { RustBox { snackbarHost() } }.single().measure(overlay)
            val rtl = layoutDirection == LayoutDirection.Rtl
            val p = intArrayOf(w, h, left, insets.getTop(this), right, bottom, bar.height,
                fab.width, fab.height, snack.width, snack.height, if (rtl) 1 else 0)
            RustUi.place(1, density, p)
            val padding = PaddingValues(
                start = p[if (rtl) 2 else 0].toDp(), top = p[1].toDp(),
                end = p[if (rtl) 0 else 2].toDp(), bottom = p[3].toDp(),
            )
            val body = subcompose(Slot.Body) { RustBox { content(padding) } }.single().measure(loose)
            layout(w, h) {
                body.place(0, 0)
                bar.place(0, 0)
                snack.place(p[6], p[7])
                fab.place(p[4], p[5])
            }
        }
    }
}

private class MenuPosition(val density: Float) : PopupPositionProvider {
    var origin by mutableStateOf(TransformOrigin.Center)
        private set

    override fun calculatePosition(
        anchorBounds: IntRect, windowSize: IntSize, layoutDirection: LayoutDirection, popupContentSize: IntSize,
    ): IntOffset {
        val (w, h) = popupContentSize
        val p = intArrayOf(windowSize.width, windowSize.height, anchorBounds.left, anchorBounds.top,
            anchorBounds.right, anchorBounds.bottom, w, h, if (layoutDirection == LayoutDirection.Rtl) 1 else 0)
        RustUi.place(2, density, p)
        origin = TransformOrigin(p[2].toFloat() / w.coerceAtLeast(1), p[3].toFloat() / h.coerceAtLeast(1))
        return IntOffset(p[0], p[1])
    }
}

private val LocalMenuMetrics = staticCompositionLocalOf<IntArray> { error("Menu item outside a menu") }
private val LocalMenuOpen = compositionLocalOf { true }

@Composable
internal fun RustDropdownMenu(
    expanded: Boolean,
    onDismissRequest: () -> Unit,
    content: @Composable RustStackScope.() -> Unit,
) {
    val reveal = rustMotion(if (expanded) 1f else 0f, track = 12, initial = 0f)
    if (!expanded && reveal.value <= 0f) return
    val density = LocalDensity.current.density
    val position = remember(density) { MenuPosition(density) }
    val window = LocalWindowInfo.current.containerDpSize
    val m = remember(window) {
        val metrics = IntArray(8)
        metrics[0] = window.width.value.toInt()
        metrics[1] = window.height.value.toInt()
        RustUi.place(3, 1f, metrics)
        metrics
    }
    // Popup owns the Android window, outside taps, Back and secure flag
    // inheritance. Retained exit frames cannot trigger stale menu actions.
    Popup(
        popupPositionProvider = position,
        onDismissRequest = { if (expanded) onDismissRequest() },
        properties = PopupProperties(focusable = true),
    ) {
        CompositionLocalProvider(LocalMenuMetrics provides m, LocalMenuOpen provides expanded) {
            val focus = LocalFocusManager.current
            val pane = stringResource(androidx.compose.ui.R.string.dropdown_menu)
            RustColumn(
                Modifier.inactiveDuringExit(expanded).semantics { paneTitle = pane }
                    .onPreviewKeyEvent {
                        if (!expanded || it.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                        when (it.key) {
                            Key.DirectionDown -> focus.moveFocus(FocusDirection.Next)
                            Key.DirectionUp -> focus.moveFocus(FocusDirection.Previous)
                            Key.Escape -> { onDismissRequest(); true }
                            else -> false
                        }
                    }.graphicsLayer {
                    transformOrigin = position.origin
                    alpha = reveal.value
                    scaleX = RustUi.motion(15, alpha, 0f, 0f)
                    scaleY = scaleX
                }.shadow(3.dp, RoundedCornerShape(4.dp))
                    .rustChrome(Chrome.Menu, fill = MaterialTheme.colorScheme.surfaceContainer)
                    .sizeIn(minWidth = m[0].dp, maxWidth = m[1].dp, maxHeight = m[2].dp)
                    .width(IntrinsicSize.Max).rustScroll(rememberScrollState()).padding(vertical = m[3].dp),
                content = content,
            )
        }
    }
}

@Composable
internal fun RustDropdownMenuItem(
    text: @Composable () -> Unit,
    onClick: () -> Unit,
    leadingIcon: (@Composable () -> Unit)? = null,
    trailingIcon: (@Composable () -> Unit)? = null,
    enabled: Boolean = true,
) {
    val width = LocalMenuMetrics.current[1]
    val source = remember { MutableInteractionSource() }
    val open = LocalMenuOpen.current
    val m = intArrayOf(width, open.bit(), enabled.bit(), (leadingIcon != null).bit(), (trailingIcon != null).bit(), 0, 0)
    RustUi.place(20, LocalDensity.current.fontScale, m)
    val colors = MaterialTheme.colorScheme
    val ink = if (enabled) colors.onSurface else colors.onSurface.copy(alpha = 0.38f)
    RustRow(
        Modifier.fillMaxWidth().heightIn(min = m[4].dp)
            .clickable(interactionSource = source, indication = null, enabled = m[0] != 0,
                role = Role.Button, onClick = onClick)
            .rustChrome(Chrome.MenuRow, ink = ink, source = source).padding(horizontal = m[2].dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(m[1].dp),
    ) {
        CompositionLocalProvider(LocalContentColor provides if (enabled) colors.onSurfaceVariant else ink) {
            if (leadingIcon != null) RustBox(Modifier.width(m[3].dp)) { leadingIcon() }
            RustBox(Modifier.weight(1f)) {
                CompositionLocalProvider(LocalContentColor provides ink) {
                    ProvideTextStyle(MaterialTheme.typography.bodyLarge, content = text)
                }
            }
            if (trailingIcon != null) RustBox(Modifier.width(m[3].dp)) { trailingIcon() }
        }
    }
}

@Composable
internal fun sheetMetrics(compact: Boolean): IntArray {
    val width = LocalWindowInfo.current.containerDpSize.width.value.toInt()
    return remember(width, compact) {
        intArrayOf(width, if (compact) 1 else 0, 0).also { RustUi.place(4, 1f, it) }
    }
}

@Composable
internal fun RustSheetHandle(height: Dp, ink: Color) {
    Spacer(Modifier.fillMaxWidth().height(height).rustChrome(Chrome.Handle, ink = ink))
}
