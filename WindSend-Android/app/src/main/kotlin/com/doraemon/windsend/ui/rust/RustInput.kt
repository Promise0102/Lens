package com.doraemon.windsend.ui.rust

import android.graphics.Canvas
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.ViewConfiguration
import android.widget.LinearLayout
import android.widget.SeekBar
import com.doraemon.windsend.protocol.device.DeviceProfile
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
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.input.key.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.semantics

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

/** SeekBar provides platform accessibility and range actions. The Rust
 * slider handles every sample, including preview, cancellation and RTL. */
internal class ThreadControl(
    private val feed: NativeFeed, private val title: Int, spec: IntArray,
) : LinearLayout(feed.context) {
    private val label = feed.text(2)
    private val density = (feed.density * 1000).toInt()
    private val slop = ViewConfiguration.get(context).scaledTouchSlop
    private var saved = 0
    private var pending = 0
    private var original = 0
    private var sample = 0f
    private var commit: (Int) -> Unit = {}
    private val track = object : SeekBar(feed.context) {
        private var pointer = -1
        private var down = 0f
        private var dragging = false

        override fun onDraw(canvas: Canvas) {
            feed.painter.draw(canvas, this, feed.edge, 13, feed.onAccent, feed.accent, sample)
        }

        override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
            val code = when (keyCode) {
                KeyEvent.KEYCODE_DPAD_LEFT -> 6
                KeyEvent.KEYCODE_DPAD_RIGHT -> 7
                KeyEvent.KEYCODE_DPAD_UP -> 8
                KeyEvent.KEYCODE_DPAD_DOWN -> 9
                KeyEvent.KEYCODE_MOVE_HOME -> 10
                KeyEvent.KEYCODE_MOVE_END -> 11
                KeyEvent.KEYCODE_PAGE_UP -> 12
                KeyEvent.KEYCODE_PAGE_DOWN -> 13
                else -> return super.onKeyDown(keyCode, event)
            }
            dispatch(code)
            return true
        }

        override fun performClick(): Boolean = super.performClick()

        fun cancelTracking() {
            pointer = -1
            dragging = false
            isPressed = false
            parent?.requestDisallowInterceptTouchEvent(false)
        }

        override fun onTouchEvent(event: MotionEvent): Boolean {
            val i = event.findPointerIndex(pointer)
            when {
                event.actionMasked == MotionEvent.ACTION_DOWN -> {
                    pointer = event.getPointerId(0)
                    down = event.x
                    isPressed = true
                }
                i < 0 || event.actionMasked == MotionEvent.ACTION_CANCEL ||
                    event.actionMasked == MotionEvent.ACTION_POINTER_UP && event.actionIndex == i -> {
                    dispatch(4)
                    cancelTracking()
                }
                event.actionMasked == MotionEvent.ACTION_MOVE -> {
                    if (!dragging && kotlin.math.abs(event.getX(i) - down) > slop) {
                        dragging = true
                        parent?.requestDisallowInterceptTouchEvent(true)
                    }
                    if (dragging) dispatch(1, event.getX(i))
                }
                event.actionMasked == MotionEvent.ACTION_UP -> {
                    requestFocus()
                    dispatch(2, event.getX(i))
                    if (!dragging) performClick()
                    cancelTracking()
                }
            }
            return true
        }
    }

    init {
        orientation = VERTICAL
        val side = feed.px(spec[5])
        setPadding(side, feed.px(spec[6]), side, 0)
        label.importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
        addView(label)
        track.apply {
            min = DeviceProfile.MIN_TRANSFER_THREADS
            max = DeviceProfile.MAX_TRANSFER_THREADS
            background = null
            isSaveEnabled = false
            isClickable = true
            isFocusable = true
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(view: SeekBar, value: Int, fromUser: Boolean) {
                    if (fromUser) dispatch(5, value.toFloat())
                }
                override fun onStartTrackingTouch(view: SeekBar) = Unit
                override fun onStopTrackingTouch(view: SeekBar) = Unit
            })
        }
        addView(track, LayoutParams.MATCH_PARENT, feed.px(spec[4]))
    }

    private fun dispatch(kind: Int, x: Float = 0f) {
        val result = intArrayOf(track.min, track.max, saved, pending, kind, track.width, density, feed.rtl.bit())
        RustUi.place(17, x, result)
        pending = result[0]
        sample = Float.fromBits(result[3])
        track.progress = pending
        track.invalidate()
        if (kind == 0 || result[2] != 0) {
            label.text = feed.res.getString(title, pending)
            track.contentDescription = label.text
        }
        if (result[1] != 0) {
            saved = pending
            commit(pending)
        }
    }

    fun bind(value: Int, change: (Int) -> Unit) {
        commit = change
        if (original == value) return
        track.cancelTracking()
        original = value
        pending = value
        saved = value
        dispatch(0)
    }
}
