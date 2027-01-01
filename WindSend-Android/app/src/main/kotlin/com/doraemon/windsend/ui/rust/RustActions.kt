package com.doraemon.windsend.ui.rust

import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.IntSize
import kotlin.math.ceil

/** The same ordered actions back canvas hit testing and Android focus traversal. */
@Composable
internal fun RustActions(actions: List<UiAction>, modifier: Modifier = Modifier) {
    if (actions.isEmpty()) return
    val measurer = rememberTextMeasurer()
    val style = MaterialTheme.typography.labelLarge
    val pixels = actions.maxOf { measurer.measure(it.label, style, softWrap = false).size.width }
    val width = ceil(pixels / LocalDensity.current.density).toInt()
    RustPanel("actions", actions = actions, labelWidth = width, modifier = modifier)
}

/** Android supplies pointer samples and the decoded bitmap. ui/widgets.rs
 * computes the transform, including double-tap focus and letterbox limits. */
@Composable
internal fun previewLayer(identity: Any?, bitmap: ImageBitmap?): Modifier {
    val image = bitmap ?: return Modifier.fillMaxSize()
    var transform by remember(identity, image) { mutableStateOf(intArrayOf(1f.toBits(), 0, 0)) }
    fun apply(size: IntSize, focus: Offset, pan: Offset, zoom: Float, double: Boolean) {
        val frame = intArrayOf(
            transform[0], transform[1], transform[2], size.width, size.height, image.width, image.height,
            focus.x.toBits(), focus.y.toBits(), pan.x.toBits(), pan.y.toBits(), double.bit(),
        )
        RustUi.place(13, zoom, frame)
        transform = frame
    }
    return Modifier.fillMaxSize()
        .onSizeChanged { transform = intArrayOf(1f.toBits(), 0, 0) }
        .pointerInput(identity, image) {
            detectTransformGestures { focus, pan, zoom, _ -> apply(size, focus, pan, zoom, false) }
        }
        .pointerInput(identity, image) {
            detectTapGestures(onDoubleTap = { apply(size, it, Offset.Zero, 1f, true) })
        }
        .graphicsLayer {
            scaleX = Float.fromBits(transform[0])
            scaleY = scaleX
            translationX = Float.fromBits(transform[1])
            translationY = Float.fromBits(transform[2])
        }
}
