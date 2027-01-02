package com.doraemon.windsend.ui.home

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.composed
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R

@Immutable
internal class LensColors(val dark: Boolean, val accent: Color) {
    val paper = if (dark) Color(0xFF090B10) else Color(0xFFF5F5F8)
    val ink = if (dark) Color(0xFFF7F8FD) else Color(0xFF11141B)
    val secondary = if (dark) Color(0xFFB2B9C8) else Color(0xFF545B6B)
    val muted = if (dark) Color(0xFF9CA6B9) else Color(0xFF60697B)
    val line = if (dark) Color(0x29FFFFFF) else Color(0x200C1D32)
    val good = if (dark) Color(0xFF71E8AC) else Color(0xFF008756)
    val waiting = if (dark) Color(0xFFFFB459) else Color(0xFFC16A00)
}

// All optical surfaces are drawn within the app. Brushes are cached per size;
// the background never requests screen capture, live blur or a polling loop.
internal fun Modifier.lensField(c: LensColors) = drawWithCache {
    val radius = maxOf(size.width, size.height)
    val blue = Brush.radialGradient(
        listOf(if (c.dark) Color(0x26345FC1) else Color(0x475C98F5), Color.Transparent),
        Offset(size.width * .94f, size.height * .34f), radius * .48f)
    val mauve = Brush.radialGradient(
        listOf(if (c.dark) Color(0x1F805DD4) else Color(0x23A283CF), Color.Transparent),
        Offset(size.width * .03f, size.height * .62f), radius * .4f)
    onDrawBehind { drawRect(c.paper); drawRect(blue); drawRect(mauve) }
}

internal enum class LensGlass { Panel, Floating, Action, Primary, Selected }

internal fun Modifier.lensGlass(c: LensColors, radius: Dp, type: LensGlass = LensGlass.Panel): Modifier =
    clip(RoundedCornerShape(radius)).contactLight(c, type).drawWithCache {
        val r = minOf(radius.toPx(), size.minDimension * .5f)
        val primary = type == LensGlass.Primary
        val nav = type == LensGlass.Floating
        val selected = type == LensGlass.Selected
        val base = when {
            primary -> if (c.dark) Color(0xFFF6F8FF) else Color(0xFF171A22)
            selected -> if (c.dark) Color(0xFF1A2232) else Color(0xFFF3F7FF)
            nav -> if (c.dark) Color(0xF0161A24) else Color(0xF0F8FAFF)
            type == LensGlass.Action -> if (c.dark) Color(0xAA262E3A) else Color(0xBFE5EBF7)
            c.dark -> Color(0x85191E29)
            else -> Color(0x86FFFFFF)
        }
        val bright = when {
            primary && !c.dark -> .085f
            primary -> .65f
            selected -> if (c.dark) .21f else .64f
            c.dark -> .105f
            else -> .53f
        }
        val face = Brush.linearGradient(
            0f to Color.White.copy(alpha = bright), .23f to Color.White.copy(alpha = bright * .26f),
            .63f to Color.Transparent, 1f to c.accent.copy(alpha = if (primary) .055f else .085f),
            start = Offset.Zero, end = Offset(size.width, size.height * 1.25f))
        val rim = Brush.linearGradient(
            0f to Color.White.copy(alpha = if (c.dark) .86f else 1f),
            .19f to Color(0x99B1D9FF), .39f to c.line, .68f to c.line,
            .92f to Color(0x82C4ACFF), 1f to Color(0xC8FFF1DD),
            start = Offset.Zero, end = Offset(size.width, size.height))
        val spread = if (selected) 1.05.dp.toPx() else .8.dp.toPx()
        val inner = Size((size.width - spread).coerceAtLeast(0f), (size.height - spread).coerceAtLeast(0f))
        val shine = Brush.verticalGradient(
            0f to Color.White.copy(alpha = if (c.dark) .14f else .5f),
            .1f to Color.Transparent, .82f to Color.Transparent,
            1f to Color(0x13588DD5))
        onDrawBehind {
            drawRoundRect(base, cornerRadius = CornerRadius(r))
            drawRoundRect(face, cornerRadius = CornerRadius(r))
            drawRoundRect(shine, cornerRadius = CornerRadius(r))
            drawRoundRect(rim, Offset(spread / 2, spread / 2), inner,
                CornerRadius((r - spread / 2).coerceAtLeast(0f)), style = Stroke(spread))
        }
    }

// The specular highlight follows a real touch without consuming the event.
// It animates the small control only, never sampling or blurring other apps.
private fun Modifier.contactLight(c: LensColors, type: LensGlass) = composed {
    var at by remember { mutableStateOf(Offset.Zero) }
    var down by remember { mutableStateOf(false) }
    val strength = animateFloatAsState(if (down) 1f else 0f,
        tween(if (down) 65 else 220), label = "Lens touch light")
    val tint = if (type == LensGlass.Primary && c.dark || type != LensGlass.Primary && !c.dark)
        Color(0xFF709EF3) else Color(0xFFD8EDFF)
    pointerInput(Unit) {
        awaitEachGesture {
            val first = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            at = first.position
            down = true
            try {
                while (true) {
                    val sample = awaitPointerEvent(PointerEventPass.Initial).changes
                        .singleOrNull { it.id == first.id } ?: break
                    if (!sample.pressed || !sample.position.x.isFinite() || !sample.position.y.isFinite()) break
                    at = sample.position
                }
            } finally {
                down = false
            }
        }
    }.drawWithContent {
        drawContent()
        val power = strength.value
        if (power > .005f) {
            val radius = minOf(112.dp.toPx(), size.maxDimension * .66f).coerceAtLeast(1f)
            drawCircle(Brush.radialGradient(
                listOf(tint.copy(alpha = power * .15f), tint.copy(alpha = 0f)), at, radius
            ), radius, at)
            val glint = Offset(at.x, .65.dp.toPx())
            drawLine(Brush.radialGradient(listOf(Color.White.copy(alpha = power * .83f), Color.Transparent),
                center = glint, radius = radius * .65f), Offset(0f, glint.y),
                Offset(size.width, glint.y), 1.2.dp.toPx())
        }
    }
}

internal enum class Mark(val outline: String) {
    Plus("M12 3V21 M3 12H21"),
    More("M4 12h.15 M12 12h.15 M20 12h.15"),
    Moon("M20.9 14.5A9 9 0 0 1 9.5 3.1A9 9 0 1 0 20.9 14.5Z"),
    Sun("M17 12A5 5 0 1 1 7 12A5 5 0 1 1 17 12 M12 1v2.6 M12 20.4V23 M1 12h2.6 M20.4 12H23 M4.2 4.2l1.9 1.9 M17.9 17.9l1.9 1.9 M4.2 19.8l1.9-1.9 M17.9 6.1l1.9-1.9"),
    Laptop("M4 16V5q0-1 1-1h14q1 0 1 1v11 M4 16h16l2.5 3q.4 1-.9 1H2.4q-1.3 0-.9-1Z"),
    Phone("M8 2h8q2 0 2 2v16q0 2-2 2H8q-2 0-2-2V4q0-2 2-2Z M11 19h2"),
    Transfer("M3 7H20l-4-4 M21 17H4l4 4"),
    Down("M6 9l6 6 6-6"),
    Right("M9 5l7 7-7 7"),
    Send("M2 6q0-2 2-2h5l3 3h8q2 0 2 2v10q0 2-2 2H4q-2 0-2-2Z M12 17v-6 M9 14l3-3 3 3"),
    Receive("M12 2v13 M7 10l5 5 5-5 M3 15v4q0 2 2 2h14q2 0 2-2v-4"),
    Clipboard("M9 4H6Q4 4 4 6v14q0 2 2 2h12q2 0 2-2V6q0-2-2-2h-3 M10 2h4q1 0 1 1v2q0 1-1 1h-4q-1 0-1-1V3q0-1 1-1Z"),
    Link("M10 13a5 5 0 0 0 7 0l3-3a5 5 0 0 0-7-7l-2 2 M14 11a5 5 0 0 0-7 0l-3 3a5 5 0 1 0 7 7l2-2"),
    In("M12 3v18 M5 14l7 7 7-7"),
    Out("M12 21V3 M5 10l7-7 7 7"),
    File("M6 2h8l5 5v13q0 2-2 2H6q-2 0-2-2V4q0-2 2-2Z M14 2v5h5 M8 12h7 M8 16h5"),
    Image("M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2 M4 16l5-5 4 4 3-3 5 5 M16.5 8a1.5 1.5 0 1 1-3 0a1.5 1.5 0 1 1 3 0"),
    X("M6 6l12 12 M6 18L18 6"),
    Check("M4 12l5 5 11-11"),
    Edit("M14 4l6 6 M4 20l5-1L21 7q1-1 0-2l-2-2q-1-1-2 0L5 15Z"),
    Settings("M10 2h4l.7 2.5 2.1.9 2.3-1.2 2.6 3.2-1.5 2.2.4 2.2 2.1 1.5-1.3 3.9-2.7.1-1.6 1.6-.1 2.7-4 1.1-1.4-2.1-2.2-.5-2.2 1.5-3.1-2.7 1.1-2.4-.8-2.1L2 14v-4l2.5-.7.9-2.1-1.2-2.3 3.2-2.6 2.2 1.5Z M16 12a4 4 0 1 1-8 0a4 4 0 1 1 8 0"),
}

@Composable
internal fun Glyph(mark: Mark, color: Color, length: Dp = 23.dp, stroke: Float = 1.75f) {
    val path = remember(mark) { PathParser().parsePathString(mark.outline).toPath() }
    Canvas(Modifier.size(length)) {
        scale(size.width / 24f, size.height / 24f, Offset.Zero) {
            drawPath(path, color, style = Stroke(width = stroke, cap = StrokeCap.Round, join = StrokeJoin.Round))
        }
    }
}

@Composable
internal fun OpticalLink(c: LensColors, connected: Boolean, busy: Boolean, modifier: Modifier) {
    Box(modifier, contentAlignment = Alignment.Center) {
        Image(
            painterResource(if (c.dark) R.drawable.lens_optic_dark else R.drawable.lens_optic_light),
            contentDescription = null, modifier = Modifier.fillMaxSize(),
        )
        BoxWithConstraints(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            val unit = minOf(maxWidth / 400f, maxHeight / 216f)
            val ink = c.ink.copy(alpha = if (connected) 1f else .82f)
            Box(Modifier.offset(x = unit * -36f)) { Glyph(Mark.Laptop, ink, unit * 38f, 1.35f) }
            Box(Modifier.offset(x = unit * 36f)) { Glyph(Mark.Phone, ink, unit * 34f, 1.4f) }
            if (busy) {
                androidx.compose.material3.CircularProgressIndicator(
                    color = ink, modifier = Modifier.size(unit * 19f), strokeWidth = unit * 1.75f)
            } else {
                Glyph(Mark.Transfer, ink, unit * 21f, 1.85f)
            }
        }
    }
}
