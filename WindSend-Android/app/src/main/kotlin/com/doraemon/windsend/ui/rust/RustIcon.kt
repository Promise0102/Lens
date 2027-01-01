package com.doraemon.windsend.ui.rust

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Fill
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp

/** Decode once per symbol/direction. The display scale and tint can animate independently. */
private class Symbol(data: FloatArray) {
    val style = if (data[1] == 1f) Fill else Stroke(data[0], cap = StrokeCap.Round, join = StrokeJoin.Round)
    val path = Path().apply {
        var i = 2
        fun next() = data[i++]
        fun rect() = Rect(next(), next(), next(), next())
        while (i < data.size) {
            when (next().toInt()) {
                0 -> moveTo(next(), next())
                1 -> lineTo(next(), next())
                2 -> addOval(Rect(Offset(next(), next()), next()))
                3 -> addRoundRect(RoundRect(rect(), CornerRadius(next())))
                4 -> arcTo(rect(), next(), next(), true)
                5 -> cubicTo(next(), next(), next(), next(), next(), next())
                else -> error("Unknown vector operation")
            }
        }
    }
}

@Composable
internal fun RustIcon(
    glyph: String,
    contentDescription: String?,
    modifier: Modifier = Modifier,
    tint: Color = LocalContentColor.current,
) {
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val symbol = if (LocalInspectionMode.current) null else remember(glyph, rtl) {
        Symbol(RustUi.glyph(glyph, rtl))
    }
    val semantics = if (contentDescription == null) Modifier else Modifier.semantics {
        this.contentDescription = contentDescription
        role = Role.Image
    }
    Canvas(modifier.size(24.dp).then(semantics)) {
        if (symbol != null) scale(size.minDimension / 24f, pivot = Offset.Zero) {
            drawPath(symbol.path, tint, style = symbol.style)
        }
    }
}
