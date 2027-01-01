package com.doraemon.windsend.shortcut

import com.doraemon.windsend.ui.rust.CanvasSegments
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustLabelAction
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.fillMaxWidth
import com.doraemon.windsend.ui.rust.RustRing
import com.doraemon.windsend.ui.rust.RustDropdownMenu
import com.doraemon.windsend.ui.rust.RustDropdownMenuItem
import com.doraemon.windsend.ui.rust.RustIcon
import com.doraemon.windsend.ui.rust.RustListItem
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustText
import com.doraemon.windsend.ui.rust.RustTextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.transfer.TransferDirection
import com.doraemon.windsend.ui.settings.listItemColorsForEnabled

@Composable
internal fun ShortcutSettingsRow(shortcuts: LauncherShortcuts, devices: List<DeviceProfile>, device: DeviceProfile? = null) {
    var editing by rememberSaveable(device?.id) { mutableStateOf(false) }
    RustListItem(
        modifier = Modifier.clickable { editing = true },
        colors = listItemColorsForEnabled(true),
        leadingContent = { RustIcon("push_pin_outlined", null) },
        headlineContent = { RustText(stringResource(R.string.shortcut_menu)) },
        supportingContent = {
            RustText(
                if (device == null) stringResource(R.string.shortcut_settings_hint)
                else stringResource(R.string.shortcut_direct_hint, device.name),
            )
        },
        trailingContent = { RustIcon("chevron_right", null) },
    )
    if (editing) ShortcutSheet(shortcuts, devices, device) { editing = false }
}

private val targetSaver = Saver<ShortcutTarget, String>(
    save = { it.suffix },
    restore = { ShortcutTarget.parse(it) ?: ShortcutTarget.Automatic },
)

private sealed interface PinnedState {
    data object Loading : PinnedState
    data object Failed : PinnedState
    data class Ready(val entries: Map<ClipboardShortcut, ShortcutAppearance>) : PinnedState
}

@Composable
private fun ShortcutSheet(
    shortcuts: LauncherShortcuts,
    devices: List<DeviceProfile>,
    fixed: DeviceProfile?,
    onDismiss: () -> Unit,
) {
    val drafts = rememberSaveableStateHolder()
    var pinned by remember(shortcuts) { mutableStateOf<PinnedState>(PinnedState.Loading) }
    var revision by remember { mutableIntStateOf(0) }
    var busy by remember { mutableStateOf(false) }
    var direction by rememberSaveable { mutableStateOf(TransferDirection.UPLOAD) }
    var selected by rememberSaveable(stateSaver = targetSaver) { mutableStateOf<ShortcutTarget>(ShortcutTarget.Automatic) }
    val target = fixed?.let { ShortcutTarget.Device(it.id) } ?: selected
    val device = devices.firstOrNull { it.id == (target as? ShortcutTarget.Device)?.id }
    val missing = target is ShortcutTarget.Device && device == null
    val shortcut = ClipboardShortcut(direction, target)

    // Launchers may confirm or decline a pin without delivering a callback.
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { revision++ }
    LaunchedEffect(shortcuts, revision) {
        pinned = shortcuts.load()?.let { PinnedState.Ready(it) } ?: PinnedState.Failed
    }

    ShortcutEditorSheet(R.string.shortcut_menu, 12.dp, onDismiss) {
        TargetChoice(target, device, devices, fixed == null && devices.isNotEmpty(), !busy) {
            selected = it
        }
        if (missing) return@ShortcutEditorSheet
        CanvasSegments(TransferDirection.entries.map { it to stringResource(it.label) },
            direction, enabled = !busy) { direction = it }
        when (val snapshot = pinned) {
            PinnedState.Loading -> RustBox(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                RustRing()
            }
            PinnedState.Failed -> {
                RustText(stringResource(R.string.shortcut_load_failed))
                RustLabelAction(stringResource(R.string.common_retry), onClick = { revision++ })
            }
            is PinnedState.Ready -> drafts.SaveableStateProvider(shortcut.id) {
                ShortcutEditor(
                    shortcuts = shortcuts,
                    shortcut = shortcut,
                    deviceName = device?.name,
                    pinned = snapshot.entries[shortcut],
                    busy = busy,
                    setBusy = { busy = it },
                    onPublished = { revision++ },
                )
            }
        }
    }
}

@Composable
private fun TargetChoice(
    target: ShortcutTarget,
    device: DeviceProfile?,
    devices: List<DeviceProfile>,
    selectable: Boolean,
    enabled: Boolean,
    onSelect: (ShortcutTarget) -> Unit,
) {
    var expanded by remember { mutableStateOf(false) }
    val automatic = stringResource(R.string.shortcut_automatic)
    if (selectable) RustBox {
        val name = when (target) {
            ShortcutTarget.Automatic -> automatic
            is ShortcutTarget.Device -> device?.name ?: stringResource(R.string.shortcut_removed)
        }
        RustTextButton(onClick = { expanded = true }, enabled = enabled) {
            RustText(stringResource(R.string.shortcut_target, name))
            RustIcon("chevron_right", null)
        }
        RustDropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            val choices = listOf(ShortcutTarget.Automatic to automatic) +
                devices.map { ShortcutTarget.Device(it.id) to it.name }
            for ((item, label) in choices) {
                RustDropdownMenuItem(text = { RustText(label) }, onClick = { expanded = false; onSelect(item) })
            }
        }
    }
    val hint = when (target) {
        ShortcutTarget.Automatic -> stringResource(R.string.shortcut_automatic_hint)
        is ShortcutTarget.Device -> if (device == null) stringResource(R.string.shortcut_removed)
        else stringResource(R.string.shortcut_direct_hint, device.name)
    }
    RustText(hint, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
}
