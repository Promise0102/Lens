package com.doraemon.windsend.ui.home

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.RustPanel
import com.doraemon.windsend.ui.rust.UiAction
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import com.doraemon.windsend.ui.rust.rustScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.ui.device.deviceAddressLabel

// Menu role and localized Android label.
private enum class Command(val role: String, val label: Int) {
    Folder("files", R.string.device_menu_send_folder),
    Media("media", R.string.device_menu_send_media),
    Ping("ping", R.string.device_menu_test_connection),
    Sync("sync", R.string.device_menu_sync_clipboard),
    Live("live", R.string.device_menu_live_clipboard_sync),
    Edit("edit", R.string.device_menu_edit),
    Delete("delete", R.string.device_menu_delete),
}

@Composable
internal fun DeviceActionsDialog(
    device: DeviceProfile,
    clipboardActionsEnabled: Boolean,
    transferActionsEnabled: Boolean,
    onTransferFolder: () -> Unit,
    onTransferMedia: () -> Unit,
    onPing: () -> Unit,
    onSyncClipboard: () -> Unit,
    onOpenClipboardSync: () -> Unit,
    onEdit: () -> Unit,
    onDelete: () -> Unit,
    onDismiss: () -> Unit,
) {
    val menu = remember(device.actionPasteFile, clipboardActionsEnabled, transferActionsEnabled) {
        RustUi.page(6, intArrayOf(device.actionPasteFile.bit(), clipboardActionsEnabled.bit(), transferActionsEnabled.bit()))
    }
    val commands = menu.drop(3).map { Command.entries[it / 2] }
    val actions = commands.mapIndexed { index, command ->
        UiAction(command.role, stringResource(command.label), enabled = menu[index + 3] and 1 != 0) {
            onDismiss()
            when (command) {
                Command.Folder -> onTransferFolder()
                Command.Media -> onTransferMedia()
                Command.Ping -> onPing()
                Command.Sync -> onSyncClipboard()
                Command.Live -> onOpenClipboardSync()
                Command.Edit -> onEdit()
                Command.Delete -> onDelete()
            }
        }
    }
    Dialog(onDismissRequest = onDismiss) {
        RustPanel("commands", device.name, deviceAddressLabel(device),
            modifier = Modifier.widthIn(max = menu[0].dp).rustScroll(rememberScrollState()),
            relay = device.isRelayOnly, actions = actions)
    }
}
