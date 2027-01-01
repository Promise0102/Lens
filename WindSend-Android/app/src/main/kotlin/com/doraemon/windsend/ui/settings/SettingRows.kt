package com.doraemon.windsend.ui.settings

import com.doraemon.windsend.ui.rust.RustCard
import com.doraemon.windsend.ui.rust.RustStackScope
import com.doraemon.windsend.ui.rust.RustPanel
import com.doraemon.windsend.ui.rust.UiAction
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ListItemColors
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R

internal const val DISABLED_CONTENT_ALPHA: Float = 0.38f
private const val SECTION_CARD_BORDER_ALPHA: Float = 0.72f

/**
 * Grouped Material 3 card container for Settings and Device Settings sections.
 *
 * Uses `surfaceContainerLow` plus a hairline outline border (and transparent inner `ListItem`
 * containers via [listItemColorsForEnabled]) so grouped rows stay visually distinct from the
 * page surface instead of blending flatly into `colorScheme.surface`.
 */
@Composable
internal fun SettingsSectionCard(
    modifier: Modifier = Modifier,
    content: @Composable RustStackScope.() -> Unit,
) {
    RustCard(
        modifier = modifier.fillMaxWidth(),
        colors = CardDefaults.outlinedCardColors(
            containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
        ),
        border = BorderStroke(
            width = 1.dp,
            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = SECTION_CARD_BORDER_ALPHA),
        ),
        content = content,
    )
}

@Composable
internal fun listItemColorsForEnabled(enabled: Boolean): ListItemColors {
    if (enabled) {
        return ListItemDefaults.colors(containerColor = Color.Transparent)
    }
    val dimmed = MaterialTheme.colorScheme.onSurface.copy(alpha = DISABLED_CONTENT_ALPHA)
    return ListItemDefaults.colors(
        containerColor = Color.Transparent,
        headlineColor = dimmed,
        supportingColor = dimmed,
        leadingIconColor = dimmed,
        trailingIconColor = dimmed,
    )
}

@Composable
internal fun SwitchSettingRow(
    headlineText: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    supportingText: String? = null,
    glyph: String? = null,
    info: UiAction? = null,
) = RustPanel("toggle", headlineText, supportingText.orEmpty(), modifier, open = checked, glyph = glyph,
    actions = listOfNotNull(info, UiAction("main", enabled = enabled) { onCheckedChange(!checked) }))

@Composable
internal fun NavigationSettingRow(
    @androidx.annotation.StringRes titleRes: Int,
    glyph: String,
    detail: String,
    reset: (() -> Unit)? = null,
    onClick: () -> Unit,
) {
    val resetText = stringResource(R.string.settings_save_dir_reset)
    RustPanel("row", stringResource(titleRes), detail, glyph = glyph, actions = buildList {
        add(UiAction("main", tap = onClick))
        if (reset != null) add(UiAction("reset", resetText, tap = reset))
    })
}

@Composable
internal fun BackupSettingsRow(onOpenBackup: () -> Unit) {
    NavigationSettingRow(R.string.backup_title, "backup",
        stringResource(R.string.backup_subtitle), onClick = onOpenBackup)
}
