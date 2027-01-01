package com.doraemon.windsend.ui.rust

import androidx.compose.foundation.text.BasicText
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Typography
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.isSpecified
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.layout.FirstBaseline
import androidx.compose.ui.layout.LastBaseline
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.semantics.getTextLayoutResult
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.sp
import kotlin.math.roundToInt

/** Field editors and selectable text use the same scale as the Rust draw commands. */
@Composable
internal fun rustTypography(): Typography {
    if (LocalInspectionMode.current) return Typography()
    return remember {
        val scale = RustUi.page(5, intArrayOf())
        fun face(id: Int): TextStyle {
            val i = id * 4
            return TextStyle(
                fontSize = scale[i].sp, lineHeight = scale[i + 1].sp,
                fontWeight = FontWeight(scale[i + 2]), letterSpacing = (scale[i + 3] / 100f).sp,
            )
        }
        Typography(
            labelSmall = face(0), labelMedium = face(1), labelLarge = face(2),
            bodySmall = face(3), bodyMedium = face(4), bodyLarge = face(5),
            titleSmall = face(6), titleMedium = face(7), titleLarge = face(8),
            headlineSmall = face(9),
        )
    }
}

@Composable
internal fun RustText(
    text: String,
    modifier: Modifier = Modifier,
    color: Color = Color.Unspecified,
    fontWeight: FontWeight? = null,
    fontFamily: FontFamily? = null,
    textAlign: TextAlign? = null,
    overflow: TextOverflow = TextOverflow.Clip,
    maxLines: Int = Int.MAX_VALUE,
    style: TextStyle = LocalTextStyle.current,
    selectable: Boolean = false,
) {
    val ink = when {
        color.isSpecified -> color
        style.color.isSpecified -> style.color
        else -> LocalContentColor.current
    }
    val face = style.copy(
        color = ink, fontWeight = fontWeight ?: style.fontWeight,
        fontFamily = fontFamily ?: style.fontFamily, textAlign = textAlign ?: style.textAlign,
    )
    // Explicitly selectable text needs the platform selection registrar.
    // All other labels expose text and layout semantics on the painted node.
    if (selectable || LocalInspectionMode.current) {
        BasicText(text, modifier, style = face, overflow = overflow, maxLines = maxLines)
        return
    }
    val measurer = rememberTextMeasurer(cacheSize = 1)
    val label = remember(text) { AnnotatedString(text) }
    val port = remember { CanvasPort() }
    val metrics = remember { FloatArray(6) }
    var paragraph by remember { mutableStateOf<TextLayoutResult?>(null) }
    Layout(
        content = {},
        modifier = modifier.semantics {
            this.text = label
            getTextLayoutResult { results -> paragraph?.let { results.add(it) } ?: false }
        }.drawBehind {
            val run = paragraph ?: return@drawBehind
            metrics[0] = size.width
            metrics[1] = size.height
            metrics[2] = run.size.width.toFloat()
            metrics[3] = run.size.height.toFloat()
            metrics[4] = when (face.textAlign) {
                TextAlign.Center -> 1f
                TextAlign.End -> 2f
                else -> 0f
            }
            metrics[5] = if (layoutDirection == LayoutDirection.Rtl) 1f else 0f
            port.target = this
            port.run = run
            try {
                port.drawControl(Chrome.Paragraph.id, metrics, 0, ink.toArgb(), 0)
            } finally {
                port.target = null
                port.run = null
            }
        },
    ) { _, bounds ->
        // Android shapes the original Unicode text, including font fallback,
        // bidi runs, ligatures and ellipsis. Only pixel extents enter Rust.
        val run = measurer.measure(label, style = face, maxLines = maxLines, overflow = overflow,
            constraints = bounds.copy(minWidth = 0, minHeight = 0))
        paragraph = run
        layout(maxOf(bounds.minWidth, run.size.width), maxOf(bounds.minHeight, run.size.height),
            mapOf(FirstBaseline to run.firstBaseline.roundToInt(), LastBaseline to run.lastBaseline.roundToInt())) {}
    }
}
