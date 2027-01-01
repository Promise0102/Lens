package com.doraemon.windsend.shortcut

import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustRow
import com.doraemon.windsend.ui.rust.RustStackScope
import com.doraemon.windsend.ui.rust.RustLabelAction
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import com.doraemon.windsend.ui.rust.Chrome
import com.doraemon.windsend.ui.rust.rustChrome
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import com.doraemon.windsend.ui.rust.RustIcon
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustField
import com.doraemon.windsend.ui.rust.RustText
import com.doraemon.windsend.ui.rust.RustTextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.foundation.Image
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.transfer.TransferDirection

private val palette = listOf(
    ShortcutAppearance.default(TransferDirection.UPLOAD).background,
    ShortcutAppearance.default(TransferDirection.DOWNLOAD).background,
    0xFFFFB330.toInt(), 0xFFE14F38.toInt(), 0xFF923FA9.toInt(), 0xFF364150.toInt(),
)
private const val SYMBOLS_PER_ROW = 5

@Composable
internal fun ColorChoices(
    rgb: String,
    onColor: (String) -> Unit,
    showHex: Boolean,
    onShowHex: (Boolean) -> Unit,
    enabled: Boolean,
) {
    val selected = parseShortcutColor(rgb)
    RustColumn {
        RustRow(verticalAlignment = Alignment.CenterVertically) {
            RustText(
                stringResource(R.string.shortcut_background_color),
                modifier = Modifier.weight(1f),
                style = MaterialTheme.typography.titleSmall,
            )
            RustTextButton(onClick = { onShowHex(!showHex) }, enabled = enabled && selected != null) {
                RustText(if (selected == null) "#" else "#" + selected.rgbHex())
                RustIcon("edit", null, Modifier.padding(start = 6.dp).size(16.dp))
            }
        }
        RustRow(Modifier.fillMaxWidth().selectableGroup()) {
            for (color in palette) {
                val active = selected == color
                RustBox(
                    Modifier.weight(1f).height(48.dp).clip(CircleShape)
                        .selectable(active, enabled, Role.RadioButton) { onColor(color.rgbHex()) }
                        .semantics { contentDescription = "#" + color.rgbHex() },
                    contentAlignment = Alignment.Center,
                ) {
                    RustBox(Modifier.size(42.dp).rustChrome(Chrome.Swatch, fill = Color(color),
                        ink = MaterialTheme.colorScheme.onSurface, selected = active))
                }
            }
        }
        if (showHex) {
            RustField(
                value = rgb,
                onValueChange = { onColor(it.trim().removePrefix("#")) },
                label = { RustText(stringResource(R.string.shortcut_background_color)) },
                prefix = { RustText("#") },
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Ascii, autoCorrectEnabled = false),
                enabled = enabled,
                singleLine = true,
                isError = selected == null,
                supportingText = if (selected == null) {
                    { RustText(stringResource(R.string.shortcut_color_invalid)) }
                } else null,
                modifier = Modifier.fillMaxWidth(),
            )
        }
    }
}

@Composable
internal fun ArtworkChoices(
    selected: ShortcutArtwork,
    onSelect: (ShortcutArtwork) -> Unit,
    onPickPhoto: () -> Unit,
    enabled: Boolean,
) {
    RustColumn(Modifier.selectableGroup(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        RustRow(verticalAlignment = Alignment.CenterVertically) {
            RustText(
                stringResource(R.string.shortcut_icon),
                modifier = Modifier.weight(1f),
                style = MaterialTheme.typography.titleSmall,
            )
            RustLabelAction(stringResource(R.string.shortcut_pick_image), onClick = onPickPhoto, enabled = enabled)
        }
        ShortcutArtwork.Symbol.entries.chunked(SYMBOLS_PER_ROW).forEach { row ->
            RustRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                row.forEach { symbol ->
                    ShortcutIconChoice(symbol.glyph, symbol.description, selected == symbol, enabled) {
                        onSelect(symbol)
                    }
                }
            }
        }
    }
}

@Composable
internal fun RustStackScope.ShortcutIconChoice(
    @DrawableRes glyph: Int,
    @StringRes description: Int,
    selected: Boolean,
    enabled: Boolean,
    onSelect: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    RustBox(
        Modifier.weight(1f).height(48.dp).clip(MaterialTheme.shapes.medium)
            .rustChrome(Chrome.Page, fill = if (selected) colors.primaryContainer else colors.surfaceContainerHigh)
            .selectable(selected, enabled, Role.RadioButton, onClick = onSelect),
        contentAlignment = Alignment.Center,
    ) {
        // Preview the actual launcher or Quick Settings artwork, including its system mask.
        Image(
            painterResource(glyph),
            stringResource(description),
            modifier = Modifier.size(24.dp),
            colorFilter = ColorFilter.tint(if (selected) colors.onPrimaryContainer else colors.onSurfaceVariant),
        )
    }
}
