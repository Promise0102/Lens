package com.doraemon.windsend.ui.device

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.PanelStyle
import com.doraemon.windsend.ui.rust.PanelView
import com.doraemon.windsend.ui.rust.render
import com.doraemon.windsend.ui.rust.UiAction
import android.content.res.Resources
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.transfer.ConnectionMode
import com.doraemon.windsend.transfer.ActiveTransferState
import com.doraemon.windsend.transfer.TransferDirection
import com.doraemon.windsend.transfer.TransferFormatting
import com.doraemon.windsend.transfer.TransferPhase
import com.doraemon.windsend.transfer.preparationLabel

/** Keep filenames on the host. Both the share sheet and device strip
 * consume the same native row order and localized measurements. */
internal class TransferLabels(
    val subtitle: Int, val left: String, val right: String, val fraction: Float?,
)

internal fun transferLabels(resources: Resources, transfer: ActiveTransferState?, companion: Boolean = false): TransferLabels {
    val plan = RustUi.page(36, intArrayOf(
        (transfer?.phase == TransferPhase.PREPARING).bit(), (transfer?.phase == TransferPhase.TRANSFERRING).bit(),
        (!transfer?.currentFileName.isNullOrBlank()).bit(), companion.bit(), transfer?.totalFiles ?: 0,
        (transfer?.connectionMode == ConnectionMode.RELAY).bit(), ((transfer?.bytesPerSecond ?: 0L) > 0L).bit(),
    ))
    val fraction = transfer?.progressFraction
    val left = mutableListOf<String>()
    val right = mutableListOf<String>()
    if (transfer != null) for (row in plan.drop(1)) when (row) {
        0 -> left += TransferFormatting.formatBytes(transfer.transferredBytes) + " / " +
            TransferFormatting.formatBytes(transfer.totalBytes)
        1 -> left += transfer.completedFiles.toString() + "/" + transfer.totalFiles
        2 -> right += resources.getString(R.string.transfer_mode_relay)
        3 -> right += TransferFormatting.formatPercent(fraction ?: 0f).toString() + "%"
        4 -> right += TransferFormatting.formatSpeed(transfer.bytesPerSecond)
    }
    return TransferLabels(plan[0], left.joinToString(" · "), right.joinToString(" · "), fraction)
}

internal fun PanelView.transferProgress(
    resources: Resources,
    theme: PanelStyle,
    transfer: ActiveTransferState,
    onCancel: () -> Unit,
) {
    val labels = transferLabels(resources, transfer)
    val headline = if (labels.subtitle != 2) {
        resources.getString(transfer.preparationLabel)
    } else {
        val arrow = if (transfer.direction == TransferDirection.DOWNLOAD) "↓" else "↑"
        "$arrow ${transfer.currentFileName}"
    }
    render(theme, "progress", headline, labels.left, hint = labels.right, progress = labels.fraction ?: -1f,
        actions = listOf(UiAction("cancel", resources.getString(R.string.transfer_cancel), tap = onCancel)))
}
