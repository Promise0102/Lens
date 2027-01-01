package com.doraemon.windsend.ui.home

import android.content.res.Resources
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.PanelRow
import com.doraemon.windsend.ui.rust.Prompt
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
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

internal fun Resources.deviceActionsPrompt(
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
): Prompt {
    val menu = RustUi.page(6, intArrayOf(device.actionPasteFile.bit(), clipboardActionsEnabled.bit(), transferActionsEnabled.bit()))
    val commands = menu.drop(3).map { Command.entries[it / 2] }
    val actions = commands.mapIndexed { index, command ->
        UiAction(command.role, getString(command.label), enabled = menu[index + 3] and 1 != 0) {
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
    return Prompt(onDismiss, width = menu[0], owner = device, rows = listOf(
        PanelRow("commands", device.name, deviceAddressLabel(this, device),
            relay = device.isRelayOnly, actions = actions),
    ))
}
