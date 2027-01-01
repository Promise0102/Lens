package com.doraemon.windsend.ui.history

import androidx.compose.ui.viewinterop.AndroidView
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.UiAction
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustModalBottomSheet
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import com.doraemon.windsend.R
import com.doraemon.windsend.history.HistoryContentType
import com.doraemon.windsend.history.HistoryFileItem
import com.doraemon.windsend.history.HistoryTextContent
import com.doraemon.windsend.history.TransferHistoryEntry
import com.doraemon.windsend.ui.layout.centeredMaxContentWidth

@Composable
internal fun HistoryDetailSheet(
    entry: TransferHistoryEntry,
    active: () -> Boolean,
    peerDisplayName: String,
    inlineFeedback: InlineModalFeedback?,
    onDismissInlineFeedback: () -> Unit,
    onLoadTextContent: suspend (TransferHistoryEntry) -> HistoryTextContent,
    onCopyDownload: (HistoryDownloadCopy) -> Unit,
    onCopyDisplayedText: (HistoryTextContent.Readable) -> Unit,
    onPrimaryAction: () -> Unit,
    onOpenFileItem: (HistoryFileItem) -> Unit,
    onShare: () -> Unit,
    onResend: () -> Unit,
    onTogglePin: () -> Unit,
    onDelete: () -> Unit,
    onOpenDiagnostics: ((String) -> Unit)?,
    onDismiss: () -> Unit,
) {
    val resources = LocalResources.current
    // Null means loading only. Reset synchronously when a notification replaces the open entry.
    var textContent by remember(entry.id) { mutableStateOf<HistoryTextContent?>(entry.cachedFullText) }
    LaunchedEffect(entry.id) {
        if (entry.contentType == HistoryContentType.TEXT && textContent == null) {
            textContent = onLoadTextContent(entry)
        }
    }
    val context = LocalContext.current
    val colors = MaterialTheme.colorScheme
    val uri = remember(entry.id) {
        if (entry.contentType == HistoryContentType.IMAGE)
            entry.filesPayload.firstItem?.takeIf { it.hasUsableUri }?.locationUri else null
    }
    val pixels = HistoryThumbnailLoader.DETAIL_PREVIEW_PX
    var bitmap by remember(uri) {
        mutableStateOf(uri?.let { HistoryThumbnailLoader.getBestCachedThumbnail(it, pixels) })
    }
    LaunchedEffect(uri, context) {
        if (uri != null) HistoryThumbnailLoader.loadThumbnail(context, uri, pixels)?.let { bitmap = it }
    }
    val actionPlan = HistoryActionPolicy.detailActionPlan(entry, textContent)
    val downloadCopy = actionPlan.downloadCopy
    val primary = actionPlan.primaryAction
    val buttons = actionPlan.buttons.map { button ->
        when (button) {
            DetailButton.Primary -> UiAction("filled", stringResource(detailLabel(checkNotNull(primary)))) {
                when (primary) {
                    is HistoryDetailPrimaryAction.CopyText -> onCopyDisplayedText(primary.content)
                    HistoryDetailPrimaryAction.ResendToDevice -> onResend()
                    else -> onPrimaryAction()
                }
            }
            DetailButton.Share -> UiAction("outline", stringResource(R.string.history_action_share), tap = onShare)
            DetailButton.Copy -> UiAction("outline", stringResource(R.string.history_action_copy)) {
                onCopyDownload(checkNotNull(downloadCopy))
            }
            DetailButton.Resend -> UiAction("outline", stringResource(R.string.history_action_resend), tap = onResend)
            DetailButton.Delete -> UiAction("delete", stringResource(R.string.history_action_delete), tap = onDelete)
        }
    }
    RustModalBottomSheet(onDismissRequest = onDismiss, skipPartiallyExpanded = true) {
        RustColumn(Modifier.fillMaxWidth().navigationBarsPadding(), horizontalAlignment = Alignment.CenterHorizontally) {
            // One immutable body per owner. Completing a read replaces only
            // the loading viewport. An overlay or a pin update never does.
            key(entry.id, textContent != null, resources, colors.surface, colors.primary, colors.onSurface) {
                AndroidView(
                    factory = { HistoryDetails(NativeFeed(it, resources, colors), entry, textContent, active) },
                    modifier = Modifier.centeredMaxContentWidth().weight(1f, fill = false),
                    update = { it.bind(entry, peerDisplayName, bitmap, buttons, onOpenFileItem,
                        onCopyDisplayedText, onPrimaryAction, onTogglePin, onDismiss, onOpenDiagnostics) },
                )
            }
            InlineModalFeedbackBanner(inlineFeedback, onDismissInlineFeedback)
        }
    }
}

private fun detailLabel(primary: HistoryDetailPrimaryAction) = when (primary) {
    is HistoryDetailPrimaryAction.CopyText -> {
        when (primary.content) {
            is HistoryTextContent.Complete -> R.string.history_action_copy
            is HistoryTextContent.Partial -> R.string.history_action_copy_partial
        }
    }
    HistoryDetailPrimaryAction.PreviewImage -> R.string.history_action_preview
    HistoryDetailPrimaryAction.OpenFile -> R.string.history_action_open
    HistoryDetailPrimaryAction.OpenSavedFolder -> R.string.history_action_open_folder
    HistoryDetailPrimaryAction.ResendToDevice -> R.string.history_action_resend
}
