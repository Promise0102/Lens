package com.doraemon.windsend.ui.rust

import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.progressSemantics
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

// Rust selects the motion curve, duration and endpoint. A changed target cancels
// the frame producer, preserving its last sample as the start of the next one.
@Composable
internal fun rustMotion(target: Float, track: Int = 7, initial: Float = target): State<Float> {
    if (LocalInspectionMode.current) return rememberUpdatedState(target)
    val sample = remember { mutableFloatStateOf(initial) }
    LaunchedEffect(target, track) {
        playRustMotion(sample.floatValue, target, track) { sample.floatValue = it }
    }
    return sample
}

// IDs match controls.rs. Only the available space and control state go through
// JNI. Compose measures localized labels and exposes accessible hit targets.
internal enum class Chrome(val id: Int) {
    Action(1), Outline(2), Text(3), Icon(4), Chip(5), Dialog(6), Field(7),
    Radio(8), Check(9), Switch(10), Bar(11), Ring(12), Slider(13),
    Toolbar(14), Divider(15), Card(16), Page(17), Menu(18), MenuRow(19), Handle(20), Sheet(21), Surface(22), Paragraph(23), Feedback(24), Swatch(25)
}

@Composable
internal fun Modifier.rustChrome(
    kind: Chrome,
    fill: Color = Color.Transparent,
    ink: Color = MaterialTheme.colorScheme.primary,
    edge: Color = MaterialTheme.colorScheme.outlineVariant,
    selected: Boolean = false,
    source: MutableInteractionSource? = null,
    stroke: Dp = 0.dp,
    phase: State<Float>? = null,
    radius: Dp = 0.dp,
    progress: (() -> Float)? = null,
): Modifier {
    if (LocalInspectionMode.current) return this
    val port = remember { CanvasPort() }
    val metrics = remember { FloatArray(6) }
    val pressed = source?.collectIsPressedAsState()?.value == true
    val focused = source?.collectIsFocusedAsState()?.value == true
    val press = rustMotion(if (pressed) 1f else 0f, track = 8)
    val state = rustMotion(if (selected) 1f else 0f)
    return drawBehind {
        metrics[0] = size.width / density
        metrics[1] = size.height / density
        metrics[2] = progress?.invoke() ?: state.value
        val flags = kind.id or ((layoutDirection == LayoutDirection.Rtl).bit() shl 8) or (focused.bit() shl 9)
        metrics[3] = phase?.value ?: radius.value
        metrics[4] = stroke.value
        metrics[5] = press.value
        drawIntoCanvas {
            val canvas = it.nativeCanvas
            val saved = canvas.save()
            try {
                canvas.scale(density, density)
                port.canvas = canvas
                port.drawControl(flags, metrics, fill.toArgb(), ink.toArgb(), edge.toArgb())
            } finally {
                port.canvas = null
                canvas.restoreToCount(saved)
            }
        }
    }
}

@Composable
private fun Action(
    kind: Chrome, onClick: () -> Unit, modifier: Modifier, enabled: Boolean,
    padding: PaddingValues, colors: ButtonColors, selected: Boolean = false,
    content: @Composable RustStackScope.() -> Unit,
) {
    val source = remember { MutableInteractionSource() }
    val color = if (enabled) colors.contentColor else colors.disabledContentColor
    val fill = if (kind == Chrome.Outline || kind == Chrome.Chip) MaterialTheme.colorScheme.surface
        else if (enabled) colors.containerColor else colors.disabledContainerColor
    val interaction = if (kind == Chrome.Chip) Modifier.selectable(
        selected = selected, interactionSource = source, indication = null,
        enabled = enabled, role = Role.Checkbox, onClick = onClick,
    ) else Modifier.clickable(
        interactionSource = source, indication = null, enabled = enabled, role = Role.Button, onClick = onClick,
    )
    CompositionLocalProvider(LocalContentColor provides color) {
        ProvideTextStyle(MaterialTheme.typography.labelLarge) {
            RustRow(
                modifier.minimumInteractiveComponentSize().then(interaction).heightIn(min = 40.dp)
                    .rustChrome(kind, fill, color, selected = selected, source = source).padding(padding),
                horizontalArrangement = Arrangement.Center,
                verticalAlignment = Alignment.CenterVertically,
                content = content,
            )
        }
    }
}

@Composable
internal fun RustLabelAction(
    label: String, onClick: () -> Unit, modifier: Modifier = Modifier,
    enabled: Boolean = true, style: String = "plain",
) {
    val text = rememberTextMeasurer().measure(label, style = MaterialTheme.typography.labelLarge, softWrap = false)
    val slot = intArrayOf(LocalWindowInfo.current.containerDpSize.width.value.toInt(), 0, 0, (style != "plain").bit())
    RustUi.place(21, text.size.width / LocalDensity.current.density, slot)
    RustPanel("action", modifier = modifier.width(slot[1].dp),
        actions = listOf(UiAction(style, label, enabled, tap = onClick)))
}

@Composable
internal fun RustButton(
    onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
    contentPadding: PaddingValues = PaddingValues(horizontal = 20.dp, vertical = 10.dp),
    content: @Composable RustStackScope.() -> Unit,
) = Action(Chrome.Action, onClick, modifier, enabled, contentPadding, ButtonDefaults.buttonColors(), content = content)

@Composable
internal fun RustOutlinedButton(
    onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
    contentPadding: PaddingValues = PaddingValues(horizontal = 20.dp, vertical = 10.dp),
    content: @Composable RustStackScope.() -> Unit,
) = Action(Chrome.Outline, onClick, modifier, enabled, contentPadding, ButtonDefaults.outlinedButtonColors(), content = content)

@Composable
internal fun RustTextButton(
    onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
    colors: ButtonColors = ButtonDefaults.textButtonColors(),
    contentPadding: PaddingValues = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
    content: @Composable RustStackScope.() -> Unit,
) = Action(Chrome.Text, onClick, modifier, enabled, contentPadding, colors, content = content)

@Composable
internal fun RustIconButton(
    onClick: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true,
    filled: Boolean = false,
    content: @Composable () -> Unit,
) {
    val source = remember { MutableInteractionSource() }
    val colors = MaterialTheme.colorScheme
    val fill = if (!filled) Color.Transparent else if (enabled) colors.primary else colors.surfaceContainerHigh
    val color = if (!enabled) colors.onSurface.copy(alpha = 0.38f) else if (filled) colors.onPrimary else LocalContentColor.current
    CompositionLocalProvider(LocalContentColor provides color) {
        RustBox(
            modifier.minimumInteractiveComponentSize().size(40.dp)
                .clickable(source, null, enabled, role = Role.Button, onClick = onClick)
                .rustChrome(Chrome.Icon, fill = fill, ink = color, source = source),
            contentAlignment = Alignment.Center,
        ) { content() }
    }
}

@Composable
internal fun RustFilterChip(
    selected: Boolean, onClick: () -> Unit, label: @Composable () -> Unit,
    leadingIcon: (@Composable () -> Unit)? = null,
) {
    Action(Chrome.Chip, onClick, Modifier, true, PaddingValues(12.dp, 8.dp), ButtonDefaults.outlinedButtonColors(), selected) {
        if (leadingIcon != null) { leadingIcon(); Spacer(Modifier.width(6.dp)) }
        label()
    }
}

@Composable
internal fun RustAssistChip(
    onClick: () -> Unit, label: @Composable () -> Unit, leadingIcon: (@Composable () -> Unit)? = null,
) {
    RustOutlinedButton(onClick, contentPadding = PaddingValues(12.dp, 8.dp)) {
        if (leadingIcon != null) { leadingIcon(); Spacer(Modifier.width(6.dp)) }
        label()
    }
}

@Composable
private fun Choice(kind: Chrome, checked: Boolean, enabled: Boolean, modifier: Modifier, onChange: ((Boolean) -> Unit)?) {
    val colors = MaterialTheme.colorScheme
    val target = if (onChange == null) Modifier else if (kind == Chrome.Radio) Modifier.selectable(
        selected = checked, enabled = enabled, role = Role.RadioButton, onClick = { onChange(true) },
    ) else Modifier.toggleable(checked, enabled, role = if (kind == Chrome.Switch) Role.Switch else Role.Checkbox,
        onValueChange = onChange)
    val tint = if (enabled) colors.primary else colors.onSurface.copy(alpha = 0.38f)
    Spacer(
        modifier.then(target).size(if (kind == Chrome.Switch) 52.dp else 24.dp, if (kind == Chrome.Switch) 32.dp else 24.dp)
            .rustChrome(kind, colors.surface, tint, if (checked) tint else colors.outlineVariant, selected = checked),
    )
}

@Composable
internal fun RustRadio(selected: Boolean, onClick: (() -> Unit)?) =
    Choice(Chrome.Radio, selected, true, Modifier, onClick?.let { tap -> { tap() } })

@Composable
internal fun RustCheck(checked: Boolean, onCheckedChange: ((Boolean) -> Unit)?, enabled: Boolean = true) =
    Choice(Chrome.Check, checked, enabled, Modifier, onCheckedChange)

@Composable
internal fun RustSwitch(
    checked: Boolean, onCheckedChange: ((Boolean) -> Unit)?, modifier: Modifier = Modifier, enabled: Boolean = true,
) = Choice(Chrome.Switch, checked, enabled, modifier, onCheckedChange)

@Composable
internal fun RustDivider(modifier: Modifier = Modifier, color: Color = MaterialTheme.colorScheme.outlineVariant) {
    Spacer(modifier.fillMaxWidth().height(1.dp).rustChrome(Chrome.Divider, edge = color))
}

@Composable
private fun Progress(kind: Chrome, modifier: Modifier, color: Color, stroke: Dp, progress: (() -> Float)?) {
    val clock = if (progress == null) rustMotion(0f, track = 9) else null
    val value = progress?.invoke()?.takeIf { it.isFinite() }?.coerceIn(0f, 1f)
    val semantics = if (value == null) Modifier.progressSemantics() else Modifier.progressSemantics(value)
    Spacer(modifier.then(semantics).rustChrome(kind, ink = color, edge = color.copy(alpha = 0.17f),
        stroke = stroke, phase = clock, progress = { value ?: -1f }))
}

@Composable
internal fun RustRing(
    modifier: Modifier = Modifier, color: Color = MaterialTheme.colorScheme.primary,
    strokeWidth: Dp = 3.dp, progress: (() -> Float)? = null,
) = Progress(Chrome.Ring, modifier.size(40.dp), color, strokeWidth, progress)

@Composable
internal fun RustBar(modifier: Modifier = Modifier, progress: (() -> Float)? = null) =
    Progress(Chrome.Bar, modifier.fillMaxWidth().height(4.dp), MaterialTheme.colorScheme.primary, 4.dp, progress)
