package com.doraemon.windsend.shortcut

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.RustActions
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustRow
import com.doraemon.windsend.ui.rust.RustLabelAction
import android.content.Intent
import androidx.annotation.StringRes
import com.doraemon.windsend.ui.rust.Chrome
import com.doraemon.windsend.ui.rust.rustChrome
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import com.doraemon.windsend.ui.rust.RustRing
import com.doraemon.windsend.ui.rust.RustIcon
import com.doraemon.windsend.ui.rust.RustListItem
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustText
import com.doraemon.windsend.ui.rust.RustTextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.foundation.Image
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.transfer.TransferDirection
import com.doraemon.windsend.ui.settings.listItemColorsForEnabled
import kotlinx.coroutines.launch

@Composable
internal fun TileSettingsRow() {
    val context = LocalContext.current
    RustListItem(
        modifier = Modifier.clickable {
            // On Android 8–12 the locale override can supply a non-Activity context.
            context.startActivity(
                Intent(context, TilePreferencesActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        },
        colors = listItemColorsForEnabled(true),
        leadingContent = { RustIcon("quick_settings", null) },
        headlineContent = { RustText(stringResource(R.string.tile_menu)) },
        supportingContent = { RustText(stringResource(R.string.tile_settings_hint)) },
        trailingContent = { RustIcon("chevron_right", null) },
    )
}

private sealed interface TileLoad {
    data object Loading : TileLoad
    data object Failed : TileLoad
    data class Ready(val styles: TileAppearances) : TileLoad
}

@Composable
internal fun TileEditorSheet(
    tiles: ClipboardTiles,
    direction: TransferDirection,
    onSelect: (TransferDirection) -> Unit,
    onDismiss: () -> Unit,
    onSaved: () -> Unit,
) {
    var load by remember(tiles) { mutableStateOf<TileLoad>(TileLoad.Loading) }
    LaunchedEffect(tiles, load) {
        if (load == TileLoad.Loading) load = tiles.load()?.let(TileLoad::Ready) ?: TileLoad.Failed
    }
    ShortcutEditorSheet(R.string.tile_menu, 16.dp, onDismiss) {
        when (val state = load) {
            TileLoad.Loading -> RustRing(Modifier.align(Alignment.CenterHorizontally))
            TileLoad.Failed -> {
                RustText(stringResource(R.string.tile_load_failed))
                RustLabelAction(stringResource(R.string.common_retry), onClick = { load = TileLoad.Loading })
            }
            is TileLoad.Ready -> TileEditor(state.styles, direction, onSelect, tiles.addRequester) { draft ->
                val saved = tiles.save(draft)
                if (saved) onSaved()
                saved
            }
        }
    }
}

private val draftSaver = listSaver<TileAppearances, String>(
    save = { listOf(it.upload.name, it.upload.preset.key, it.download.name, it.download.preset.key) },
    restore = { TileAppearances(TileAppearance.restore(it[0], it[1]), TileAppearance.restore(it[2], it[3])) },
)

@Composable
private fun TileEditor(
    initial: TileAppearances,
    direction: TransferDirection,
    onSelect: (TransferDirection) -> Unit,
    addRequester: TileAddRequester?,
    save: suspend (TileAppearances) -> Boolean,
) {
    var draft by rememberSaveable(stateSaver = draftSaver) { mutableStateOf(initial) }
    val current = draft[direction]
    val scope = rememberCoroutineScope()
    var busy by remember { mutableStateOf(false) }
    var failed by remember(draft) { mutableStateOf(false) }

    TilePreviews(draft, direction, !busy, onSelect)
    RustText(
        stringResource(R.string.shortcut_automatic_hint),
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    // Never carry an unfinished IME composition into the other name.
    key(direction) {
        ShortcutNameField(
            name = current.name,
            label = R.string.tile_name,
            placeholder = stringResource(direction.clipboardLabel),
            maxLength = TileAppearance.MAX_NAME_LENGTH,
            enabled = !busy,
            suffix = { RustText("${current.name.codePointCount(0, current.name.length)}/${TileAppearance.MAX_NAME_LENGTH}") },
        ) { name -> draft = draft.with(direction, current.copy(name = name)) }
    }
    RustColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        RustText(
            stringResource(R.string.tile_preset, stringResource(current.preset.description)),
            style = MaterialTheme.typography.titleSmall,
        )
        RustRow(Modifier.fillMaxWidth().selectableGroup(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (preset in TilePreset.entries) {
                ShortcutIconChoice(preset.icon(direction), preset.description, current.preset == preset, !busy) {
                    draft = draft.with(direction, current.copy(preset = preset))
                }
            }
        }
    }
    val controls = RustUi.page(30, intArrayOf(
        busy.bit(), (draft != initial).bit(), (current != TileAppearance()).bit(),
        (addRequester != null).bit(), failed.bit(),
    ))
    for (row in controls.drop(2)) when (row) {
        0 -> TileAddAction(checkNotNull(addRequester), direction, initial, current != initial[direction], enabled = !busy)
        1 -> TileAddHint(R.string.tile_add_hint)
        2 -> RustText(
            stringResource(R.string.tile_save_failed),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.error,
        )
    }
    RustActions(listOf(
        UiAction("outline", stringResource(R.string.shortcut_reset), enabled = controls[0] != 0) {
            draft = draft.with(direction, TileAppearance())
        },
        UiAction("filled", stringResource(R.string.shortcut_save), enabled = controls[1] != 0) {
            if (!busy) {
                busy = true
                scope.launch {
                    try {
                        failed = !save(draft)
                    } finally {
                        busy = false
                    }
                }
            }
        },
    ))
}

@Composable
private fun TileAddAction(
    requester: TileAddRequester,
    direction: TransferDirection,
    saved: TileAppearances,
    hasChanges: Boolean,
    enabled: Boolean,
) {
    // Android allows one request per package. Feedback belongs only to the selection that initiated it.
    var pending by remember { mutableStateOf(false) }
    var result by remember(direction) { mutableStateOf<TileAddResult?>(null) }
    val label = stringResource(direction.label)
    RustColumn(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        RustTextButton(
            enabled = enabled && !pending,
            onClick = {
                if (pending) return@RustTextButton
                pending = true
                result = null
                requester.request(direction, saved) {
                    pending = false
                    result = it
                }
            },
        ) {
            RustIcon("add", contentDescription = null, modifier = Modifier.size(18.dp))
            RustText(stringResource(R.string.tile_add, label), Modifier.padding(start = 6.dp))
        }
        if (hasChanges) TileAddHint(R.string.tile_add_saved_style)
        RustColumn(Modifier.semantics { liveRegion = LiveRegionMode.Polite }) {
            when (result) {
                TileAddResult.ADDED -> TileAddHint(R.string.tile_added, label)
                TileAddResult.ALREADY_ADDED -> TileAddHint(R.string.tile_already_added, label)
                TileAddResult.NOT_ADDED -> TileAddHint(R.string.tile_add_hint)
                TileAddResult.FAILED -> {
                    RustText(stringResource(R.string.tile_add_failed), color = MaterialTheme.colorScheme.error)
                    TileAddHint(R.string.tile_add_hint)
                }
                null -> Unit
            }
        }
    }
}

@Composable
private fun TileAddHint(@StringRes message: Int, vararg args: Any) {
    RustText(
        stringResource(message, *args),
        style = MaterialTheme.typography.bodyMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun TilePreviews(
    draft: TileAppearances,
    selected: TransferDirection,
    enabled: Boolean,
    onSelect: (TransferDirection) -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val shape = MaterialTheme.shapes.large
    RustRow(Modifier.fillMaxWidth().selectableGroup(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        for (direction in TransferDirection.entries) {
            val style = draft[direction]
            val active = selected == direction
            val tint = if (active) colors.onPrimaryContainer else colors.onSurface
            RustColumn(
                Modifier.weight(1f).clip(shape)
                    .rustChrome(Chrome.Surface, fill = if (active) colors.primaryContainer else colors.surfaceContainerHigh,
                        edge = colors.primary, stroke = if (active) 2.dp else 0.dp, radius = 16.dp)
                    .selectable(active, enabled, Role.RadioButton) { onSelect(direction) }
                    .padding(horizontal = 8.dp, vertical = 14.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                RustText(stringResource(direction.label), style = MaterialTheme.typography.labelMedium, color = tint)
                Image(painterResource(style.preset.icon(direction)), null, Modifier.size(30.dp), colorFilter = ColorFilter.tint(tint))
                RustText(
                    style.label(stringResource(direction.clipboardLabel)),
                    style = MaterialTheme.typography.titleSmall,
                    color = tint,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}
