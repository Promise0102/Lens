package com.doraemon.windsend.ui.rust

import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsFocusedAsState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.focusable
import androidx.compose.foundation.progressSemantics
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.key.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.unit.LayoutDirection

// Android retains the editing connection, selection, secure transformation and
// IME actions. Rust sees only the field flags and available dimensions.
@Composable
internal fun RustField(
    value: String, onValueChange: (String) -> Unit, modifier: Modifier = Modifier,
    enabled: Boolean = true, textStyle: TextStyle = MaterialTheme.typography.bodyLarge,
    label: (@Composable () -> Unit)? = null, placeholder: (@Composable () -> Unit)? = null,
    leadingIcon: (@Composable () -> Unit)? = null, trailingIcon: (@Composable () -> Unit)? = null,
    prefix: (@Composable () -> Unit)? = null, suffix: (@Composable () -> Unit)? = null,
    supportingText: (@Composable () -> Unit)? = null, isError: Boolean = false,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default, keyboardActions: KeyboardActions = KeyboardActions.Default,
    singleLine: Boolean = false, maxLines: Int = if (singleLine) 1 else Int.MAX_VALUE, minLines: Int = 1,
    shape: Shape = MaterialTheme.shapes.large, colors: TextFieldColors = OutlinedTextFieldDefaults.colors(),
) {
    val palette = MaterialTheme.colorScheme
    val source = remember { MutableInteractionSource() }
    val focused by source.collectIsFocusedAsState()
    val width = LocalWindowInfo.current.containerDpSize.width.value.toInt()
    val plan = intArrayOf(enabled.bit(), focused.bit(), isError.bit(), value.isEmpty().bit(),
        width, (leadingIcon != null).bit() + (trailingIcon != null).bit(), 0, 0, 0)
    RustUi.place(16, LocalDensity.current.fontScale, plan)
    val accent = if (plan[0] == 3) colors.errorCursorColor else colors.cursorColor
    val line = when (plan[0]) {
        0 -> colors.disabledIndicatorColor
        2 -> colors.focusedIndicatorColor
        3 -> colors.errorIndicatorColor
        else -> colors.unfocusedIndicatorColor
    }
    val fill = when (plan[0]) {
        0 -> colors.disabledContainerColor
        2 -> colors.focusedContainerColor
        3 -> colors.errorContainerColor
        else -> colors.unfocusedContainerColor
    }.let { if (it.alpha == 0f) palette.surfaceContainerLow else it }
    val tint = when (plan[0]) {
        0 -> colors.disabledTextColor
        2 -> colors.focusedTextColor
        3 -> colors.errorTextColor
        else -> colors.unfocusedTextColor
    }
    val subtle = if (plan[0] == 3) palette.error else palette.onSurfaceVariant
    val errorMessage = stringResource(androidx.compose.ui.R.string.default_error_message)
    BasicTextField(
        value, onValueChange, modifier.semantics(mergeDescendants = true) {
            if (isError) error(errorMessage)
        }, enabled = enabled,
        textStyle = textStyle.merge(TextStyle(color = tint)), singleLine = singleLine,
        minLines = minLines, maxLines = maxLines,
        keyboardOptions = keyboardOptions, keyboardActions = keyboardActions,
        visualTransformation = visualTransformation, cursorBrush = SolidColor(accent), interactionSource = source,
        decorationBox = { editor ->
            RustColumn {
                RustRow(
                    Modifier.fillMaxWidth().heightIn(min = plan[3].dp).clip(shape)
                        .rustChrome(Chrome.Field, fill, accent, line, selected = plan[1] != 0)
                        .padding(horizontal = plan[4].dp, vertical = plan[5].dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(plan[6].dp),
                ) {
                    leadingIcon?.invoke()
                    RustColumn(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(plan[7].dp)) {
                        if (label != null) CompositionLocalProvider(LocalContentColor provides if (plan[1] != 0) accent else subtle) {
                            ProvideTextStyle(MaterialTheme.typography.labelMedium, content = label)
                        }
                        RustRow(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                            if (prefix != null) RustBox(Modifier.widthIn(max = plan[8].dp)) { prefix() }
                            RustBox(Modifier.weight(1f)) {
                                if (plan[2] != 0 && placeholder != null) {
                                    CompositionLocalProvider(LocalContentColor provides subtle) {
                                        ProvideTextStyle(textStyle, content = placeholder)
                                    }
                                }
                                editor()
                            }
                            if (suffix != null) RustBox(Modifier.widthIn(max = plan[8].dp)) { suffix() }
                        }
                    }
                    trailingIcon?.invoke()
                }
                if (supportingText != null) RustBox(Modifier.padding(start = plan[4].dp, top = 4.dp)) {
                    CompositionLocalProvider(LocalContentColor provides subtle) {
                        ProvideTextStyle(MaterialTheme.typography.bodySmall, content = supportingText)
                    }
                }
            }
        },
    )
}

@Composable
internal fun RustThreadSlider(
    value: Int,
    range: IntRange,
    onCommit: (Int) -> Unit,
    label: @Composable (Int) -> Unit,
) {
    val latest by rememberUpdatedState(onCommit)
    val source = remember { MutableInteractionSource() }
    val requester = remember { FocusRequester() }
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val density = (LocalDensity.current.density * 1000).toInt()
    var pending by remember(range, value) { mutableIntStateOf(value) }
    var saved by remember(range, value) { mutableIntStateOf(value) }
    fun event(kind: Int, sample: Float = 0f, width: Int = 0): IntArray {
        val p = intArrayOf(range.first, range.last, saved, pending, kind, width, density, rtl.bit())
        RustUi.place(17, sample, p)
        return p
    }
    fun dispatch(kind: Int, sample: Float = 0f, width: Int = 0): Boolean {
        val result = event(kind, sample, width)
        pending = result[0]
        if (result[1] != 0) {
            saved = pending
            latest(pending)
        }
        return result[2] != 0
    }
    val display = event(0)
    RustColumn(Modifier.semantics(mergeDescendants = true) {
        setProgress { dispatch(5, it) }
    }.progressSemantics(display[0].toFloat(), range.first.toFloat()..range.last.toFloat(), display[4])
        .focusRequester(requester)
        .onKeyEvent { key ->
            val kind = when (key.key) {
                Key.DirectionLeft -> 6
                Key.DirectionRight -> 7
                Key.DirectionUp -> 8
                Key.DirectionDown -> 9
                Key.MoveHome -> 10
                Key.MoveEnd -> 11
                Key.PageUp -> 12
                Key.PageDown -> 13
                else -> return@onKeyEvent false
            }
            if (key.type == KeyEventType.KeyDown) dispatch(kind)
            true
        }
        .focusable(interactionSource = source)) {
        label(display[0])
        Spacer(
            Modifier.fillMaxWidth().height(48.dp)
                .pointerInput(value, range, rtl, density) {
                    detectTapGestures {
                        requester.requestFocus()
                        dispatch(2, it.x, size.width)
                    }
                }
                .pointerInput(value, range, rtl, density) {
                    detectHorizontalDragGestures(
                        onDragStart = { requester.requestFocus(); dispatch(1, it.x, size.width) },
                        onDragEnd = { dispatch(3) },
                        onDragCancel = { dispatch(4) },
                    ) { change, _ ->
                        change.consume()
                        dispatch(1, change.position.x, size.width)
                    }
                }
                .rustChrome(Chrome.Slider, fill = MaterialTheme.colorScheme.onPrimary, source = source,
                    progress = { Float.fromBits(display[3]) }),
        )
    }
}
