package com.doraemon.windsend.ui.rust

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CardColors
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.contentColorFor
import androidx.compose.material3.surfaceColorAtElevation
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

// Rust paints the fill, outline and animated press. The Android compositor
// clips children (including images) and casts the shadow around that mask.
@Composable
internal fun RustSurface(
    modifier: Modifier = Modifier,
    radius: Dp = 0.dp,
    shape: Shape = RoundedCornerShape(radius),
    color: Color = MaterialTheme.colorScheme.surface,
    contentColor: Color = contentColorFor(color),
    border: BorderStroke? = null,
    tonalElevation: Dp = 0.dp,
    shadowElevation: Dp = 0.dp,
    onClick: (() -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    val palette = MaterialTheme.colorScheme
    val fill = if (color == palette.surface) palette.surfaceColorAtElevation(tonalElevation) else color
    val edge = (border?.brush as? SolidColor)?.value ?: Color.Transparent
    val source = if (onClick != null) remember { MutableInteractionSource() } else null
    // A passive sheet still intercepts taps on its padding above the scrim.
    val input = if (onClick == null) Modifier.semantics { isTraversalGroup = true }.pointerInput(Unit) {}
        else Modifier.clickable(interactionSource = source, indication = null, role = Role.Button, onClick = onClick)
    CompositionLocalProvider(LocalContentColor provides contentColor) {
        RustBox(
            modifier.shadow(shadowElevation, shape, clip = false).clip(shape)
                .rustChrome(Chrome.Surface, fill, contentColor, edge, source = source,
                    stroke = border?.width ?: 0.dp, radius = radius)
                .then(input),
            propagateMinConstraints = true,
        ) { content() }
    }
}

@Composable
internal fun RustCard(
    modifier: Modifier = Modifier,
    radius: Dp = 14.dp,
    colors: CardColors = CardDefaults.cardColors(),
    shadowElevation: Dp = 0.dp,
    border: BorderStroke? = null,
    content: @Composable RustStackScope.() -> Unit,
) {
    RustSurface(modifier, radius, color = colors.containerColor, contentColor = colors.contentColor,
        border = border, shadowElevation = shadowElevation) {
        RustColumn(content = content)
    }
}
