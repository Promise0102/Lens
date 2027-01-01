package com.doraemon.windsend.shortcut

import android.content.res.Resources
import com.doraemon.windsend.R
import com.doraemon.windsend.clipboard.ClipboardOutcome
import com.doraemon.windsend.transfer.ActiveTransferState
import com.doraemon.windsend.transfer.TransferDirection
import com.doraemon.windsend.transfer.preparationLabel
import com.doraemon.windsend.ui.device.transferLabels
import com.doraemon.windsend.ui.feedback.FeedbackLaunchers
import com.doraemon.windsend.ui.rust.OverlayContent
import com.doraemon.windsend.ui.rust.RustOverlayWindow
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.overlayPeer

private enum class ShortcutNode {
    Progress, Device, Transfer, Choose, Result, MessageTitle, FailedTitle, Message, Busy, NoticeTitle,
    Cancel, Background, Files, Copy, Open, Close, Retry, Missing, Share, Peer, TransferTitle, Meter, Counts, Direction,
}

internal fun RustOverlayWindow.showShortcut(
    resources: Resources,
    shortcut: ClipboardShortcut,
    state: ShortcutState,
    active: ActiveTransferState?,
    onSelect: (String) -> Unit,
    onRetry: () -> Unit,
    feedback: ShortcutFeedback?,
    launchers: FeedbackLaunchers,
    onCopy: () -> Unit,
    onBackground: () -> Unit,
    onDismiss: () -> Unit,
    onOpenApp: () -> Unit,
) {
    val phase = when (state) {
        ShortcutState.Opening -> 0
        is ShortcutState.Running -> 1
        is ShortcutState.Transferring -> 2
        is ShortcutState.Choose -> 3
        is ShortcutState.Finished -> 4
        ShortcutState.NoDevices -> 5
        ShortcutState.Removed -> 6
        ShortcutState.LoadFailed -> 7
        ShortcutState.Closed, ShortcutState.Background -> return
    }
    val finished = state as? ShortcutState.Finished
    val files = feedback?.fileActions
    val peers = (state as? ShortcutState.Choose)?.devices.orEmpty()
    val labels = active?.let { transferLabels(resources, it) }
    val counts = listOfNotNull(labels?.left, labels?.right).filter { it.isNotEmpty() }.joinToString(" · ")
    val tree = RustUi.page(58, intArrayOf(phase, feedback?.status?.ordinal ?: -1,
        (active != null).bit(), (finished?.result is ClipboardOutcome.Files).bit(), (files != null).bit(),
        (finished?.copySource != null).bit(), (files?.share != null).bit(), peers.size, counts.isNotEmpty().bit()))
    val upload = shortcut.direction == TransferDirection.UPLOAD
    fun label(id: Int, callback: (() -> Unit)? = null) = OverlayContent(resources.getString(id), click = callback)
    bind(state, tree, onDismiss) { id, index ->
        when (ShortcutNode.entries[id]) {
            ShortcutNode.Progress -> OverlayContent(icon = if (upload) "arrow_upward" else "arrow_downward")
            ShortcutNode.TransferTitle -> label(if (upload) R.string.shortcut_uploading else R.string.shortcut_downloading)
            ShortcutNode.Device -> OverlayContent(when (state) {
                is ShortcutState.Running -> state.device.name
                is ShortcutState.Transferring -> state.device.name
                else -> checkNotNull(finished).device.name
            })
            ShortcutNode.Transfer -> {
                val transfer = checkNotNull(active)
                if (labels?.subtitle == 2) {
                    val arrow = if (transfer.direction == TransferDirection.DOWNLOAD) "↓" else "↑"
                    OverlayContent("$arrow ${transfer.currentFileName}")
                } else label(transfer.preparationLabel)
            }
            ShortcutNode.Counts -> OverlayContent(counts)
            ShortcutNode.Meter -> OverlayContent(fraction = labels?.fraction)
            ShortcutNode.Choose -> label(if (upload) R.string.shortcut_choose_upload else R.string.shortcut_choose_download)
            ShortcutNode.Peer -> {
                val peer = peers[index]
                overlayPeer(resources, peer) { onSelect(peer.id) }
            }
            ShortcutNode.Result -> OverlayContent(icon = when (feedback?.status) {
                ShortcutStatus.SUCCESS -> "check"
                ShortcutStatus.FAILURE -> "close"
                else -> "info"
            })
            ShortcutNode.MessageTitle, ShortcutNode.Message -> OverlayContent(checkNotNull(feedback).message(resources))
            ShortcutNode.FailedTitle -> label(if (upload) R.string.shortcut_upload_failed else R.string.shortcut_download_failed)
            ShortcutNode.Busy -> label(R.string.shortcut_transfer_not_started)
            ShortcutNode.NoticeTitle -> label(R.string.shortcut_notice)
            ShortcutNode.Files -> label(R.string.feedback_action_open) { launchers.open(checkNotNull(files).open) }
            ShortcutNode.Share -> label(R.string.feedback_action_share) { launchers.share(checkNotNull(files?.share)) }
            ShortcutNode.Direction -> label(shortcut.direction.label)
            ShortcutNode.Missing -> label(when (state) {
                ShortcutState.NoDevices -> R.string.shortcut_no_devices
                ShortcutState.Removed -> R.string.shortcut_removed
                else -> R.string.err_device_load_failed
            })
            ShortcutNode.Cancel -> label(R.string.common_cancel, onDismiss)
            ShortcutNode.Background -> label(R.string.share_continue_background, onBackground)
            ShortcutNode.Copy -> label(R.string.history_action_copy, onCopy)
            ShortcutNode.Open -> label(R.string.share_open_app, onOpenApp)
            ShortcutNode.Close -> label(R.string.common_close, onDismiss)
            ShortcutNode.Retry -> label(R.string.common_retry, onRetry)
        }
    }
}
