package com.doraemon.windsend.share

import android.content.res.Resources
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.transfer.ActiveTransferState
import com.doraemon.windsend.ui.device.transferLabels
import com.doraemon.windsend.ui.rust.OverlayContent
import com.doraemon.windsend.ui.rust.RustOverlayWindow
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.overlayPeer

private enum class ShareNode {
    Title, Message, Peer, Reason, Payload, Transfer, Meter, Counts, Handle, Unconfirmed,
    Diagnostics, Close, Reload, OpenApp, Cancel, Background, Switch, Retry, ResendFiles, ResendText, RetryText,
}

internal fun RustOverlayWindow.showShare(
    resources: Resources, state: ShareSheetState, payload: SharedPayload, active: ActiveTransferState?,
    onSelect: (DeviceProfile) -> Unit, onRetry: () -> Unit, onSwitch: () -> Unit, onBackground: () -> Unit,
    onOpenApp: () -> Unit, onDiagnostics: (String) -> Unit, onDismiss: () -> Unit,
) {
    val phase = when (state) {
        ShareSheetState.LoadingDevices -> 0
        is ShareSheetState.DeviceLoadFailed -> 1
        ShareSheetState.NoDevices -> 2
        is ShareSheetState.SelectDevice -> 3
        is ShareSheetState.Sending -> 4
        is ShareSheetState.Failed -> 5
        is ShareSheetState.CompanionTargetUnavailable -> 6
        is ShareSheetState.CompanionTextFailed -> 7
    }
    val trace = when (state) {
        is ShareSheetState.DeviceLoadFailed -> state.diagnosticOpId
        is ShareSheetState.Failed -> state.diagnosticOpId
        is ShareSheetState.CompanionTextFailed -> state.diagnosticOpId
        is ShareSheetState.CompanionTargetUnavailable -> state.diagnosticOpId
        else -> null
    }
    val failure = when (state) {
        is ShareSheetState.Failed -> state.failure
        is ShareSheetState.CompanionTextFailed -> state.failure
        else -> null
    }
    val files = payload is SharedPayload.Files
    val peers = state as? ShareSheetState.SelectDevice
    val labels = (state as? ShareSheetState.Sending)?.let {
        transferLabels(resources, active, it.phase == ShareSendPhase.CompanionText)
    }
    val counts = listOfNotNull(labels?.left, labels?.right).filter { it.isNotEmpty() }.joinToString(" · ")
    val tree = RustUi.page(59, intArrayOf(phase, files.bit(),
        (failure?.summary() == ShareFailure.Summary.Unconfirmed).bit(),
        (state is ShareSheetState.Failed && state.canSwitchDevice).bit(), (!trace.isNullOrBlank()).bit(),
        (active != null).bit(), peers?.devices?.size ?: 0, (peers?.reason == PickerReason.TargetUnavailable).bit(),
        labels?.subtitle ?: 0, counts.isNotEmpty().bit()))
    fun label(id: Int, tap: (() -> Unit)? = null) = OverlayContent(resources.getString(id), click = tap)
    bind(state, tree, onDismiss) { id, index ->
        when (ShareNode.entries[id]) {
            ShareNode.Handle -> OverlayContent()
            ShareNode.Meter -> OverlayContent(fraction = labels?.fraction)
            ShareNode.Counts -> OverlayContent(counts)
            ShareNode.Title -> when (state) {
                is ShareSheetState.SelectDevice -> label(R.string.share_select_device_title)
                is ShareSheetState.Sending -> OverlayContent(resources.getString(R.string.share_sending_to, state.device.name))
                ShareSheetState.NoDevices -> label(R.string.share_no_devices_title)
                is ShareSheetState.Failed -> OverlayContent(resources.getString(R.string.share_failed_title, state.device.name))
                is ShareSheetState.CompanionTargetUnavailable -> label(R.string.share_files_already_sent)
                is ShareSheetState.CompanionTextFailed -> OverlayContent(resources.getString(R.string.share_files_sent_title, state.device.name))
                else -> label(R.string.home_title)
            }
            ShareNode.Unconfirmed -> OverlayContent(resources.getString(R.string.share_unconfirmed_title,
                (state as ShareSheetState.Failed).device.name))
            ShareNode.Message -> when (state) {
                ShareSheetState.NoDevices -> label(R.string.share_no_devices_body)
                is ShareSheetState.Failed -> OverlayContent(state.failure.message(resources, files))
                is ShareSheetState.CompanionTargetUnavailable -> label(R.string.share_companion_target_unavailable)
                is ShareSheetState.CompanionTextFailed -> OverlayContent(resources.getString(
                    R.string.share_companion_text_status, state.failure.message(resources, files = false)))
                else -> label(R.string.err_device_load_failed)
            }
            ShareNode.Peer -> {
                val peer = checkNotNull(peers).devices[index]
                overlayPeer(resources, peer) { onSelect(peer) }
            }
            ShareNode.Reason -> label(R.string.share_target_unavailable)
            ShareNode.Payload -> OverlayContent(payload.subtitle(resources))
            ShareNode.Transfer -> when (labels?.subtitle) {
                1 -> label(R.string.share_sending_companion_text)
                2 -> OverlayContent(active?.currentFileName.orEmpty())
                else -> label(R.string.transfer_preparing)
            }
            ShareNode.Diagnostics -> label(R.string.feedback_action_diagnostics) { onDiagnostics(checkNotNull(trace)) }
            ShareNode.Close -> label(R.string.common_close, onDismiss)
            ShareNode.Reload -> label(R.string.common_retry, onRetry)
            ShareNode.OpenApp -> label(R.string.share_open_app, onOpenApp)
            ShareNode.Cancel -> label(R.string.common_cancel, onDismiss)
            ShareNode.Background -> label(R.string.share_continue_background, onBackground)
            ShareNode.Switch -> label(R.string.share_switch_device, onSwitch)
            ShareNode.Retry -> label(R.string.share_retry, onRetry)
            ShareNode.ResendFiles -> label(R.string.share_resend_files, onRetry)
            ShareNode.ResendText -> label(R.string.share_resend_text, onRetry)
            ShareNode.RetryText -> label(R.string.share_retry_text, onRetry)
        }
    }
}
