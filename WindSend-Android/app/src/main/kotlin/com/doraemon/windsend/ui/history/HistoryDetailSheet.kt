package com.doraemon.windsend.ui.history

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.RustActions
import com.doraemon.windsend.ui.rust.RustSurface
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustRow
import com.doraemon.windsend.ui.rust.UiAction
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import com.doraemon.windsend.ui.rust.Chrome
import com.doraemon.windsend.ui.rust.rustChrome
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import com.doraemon.windsend.ui.rust.RustFling
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.contextmenu.builder.item
import androidx.compose.foundation.text.contextmenu.data.TextContextMenuKeys
import androidx.compose.foundation.text.contextmenu.modifier.appendTextContextMenuComponents
import androidx.compose.foundation.text.contextmenu.modifier.filterTextContextMenuComponents
import androidx.compose.foundation.text.selection.SelectionContainer
import com.doraemon.windsend.ui.rust.rustScroll
import com.doraemon.windsend.ui.rust.RustAssistChip
import com.doraemon.windsend.ui.rust.RustRing
import androidx.compose.material3.ExperimentalMaterial3Api
import com.doraemon.windsend.ui.rust.RustDivider
import com.doraemon.windsend.ui.rust.RustIcon
import com.doraemon.windsend.ui.rust.RustIconButton
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustModalBottomSheet
import com.doraemon.windsend.ui.rust.RustText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.history.HistoryContentType
import com.doraemon.windsend.history.HistoryDirection
import com.doraemon.windsend.history.HistoryFileItem
import com.doraemon.windsend.history.HistoryTextContent
import com.doraemon.windsend.history.HistoryUriAccess
import com.doraemon.windsend.history.TransferHistoryEntry
import com.doraemon.windsend.platform.ProvideAppClipboard
import com.doraemon.windsend.transfer.TransferFormatting
import com.doraemon.windsend.ui.layout.centeredMaxContentWidth
import java.text.NumberFormat

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun HistoryDetailSheet(
    entry: TransferHistoryEntry,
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
    val actionPlan = HistoryActionPolicy.detailActionPlan(entry, textContent)

    RustModalBottomSheet(
        onDismissRequest = onDismiss,
        skipPartiallyExpanded = true,
    ) {
        RustColumn(
            modifier = Modifier
                .fillMaxWidth()
                .navigationBarsPadding(),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            RustColumn(
                modifier = Modifier
                    .centeredMaxContentWidth()
                    .rustScroll(rememberScrollState())
                    .padding(horizontal = 20.dp)
                    .padding(bottom = 20.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                RustRow(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    val typeGlyph = when (entry.contentType) {
                        HistoryContentType.TEXT -> "description"
                        HistoryContentType.FILE -> "file_present"
                        HistoryContentType.IMAGE -> "image"
                        HistoryContentType.BATCH -> "folder"
                    }
                    val typeLabelRes = when (entry.contentType) {
                        HistoryContentType.TEXT -> R.string.history_type_text
                        HistoryContentType.FILE -> R.string.history_type_file
                        HistoryContentType.IMAGE -> R.string.history_type_image
                        HistoryContentType.BATCH -> R.string.history_type_batch
                    }
                    RustBox(
                        modifier = Modifier
                            .size(44.dp)
                            .clip(RoundedCornerShape(12.dp))
                            .rustChrome(Chrome.Page, fill = MaterialTheme.colorScheme.primaryContainer),
                        contentAlignment = Alignment.Center,
                    ) {
                        RustIcon(
                            glyph = typeGlyph,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onPrimaryContainer,
                            modifier = Modifier.size(22.dp),
                        )
                    }
                    Spacer(modifier = Modifier.width(12.dp))
                    RustColumn(modifier = Modifier.weight(1f)) {
                        RustText(
                            text = stringResource(typeLabelRes),
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                        )
                        RustText(
                            text = formatHistoryFullTimestamp(resources, entry.createdAtEpochMs),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    RustIconButton(onClick = onTogglePin) {
                        RustIcon(
                            glyph = if (entry.isPinned) "push_pin" else "push_pin_outlined",
                            contentDescription = stringResource(
                                if (entry.isPinned) R.string.history_action_unpin else R.string.history_action_pin,
                            ),
                            tint = if (entry.isPinned) {
                                MaterialTheme.colorScheme.primary
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant
                            },
                        )
                    }
                    RustIconButton(onClick = onDismiss) {
                        RustIcon(
                            glyph = "close",
                            contentDescription = stringResource(R.string.common_close),
                        )
                    }
                }

                RustSurface(
                    modifier = Modifier.fillMaxWidth(),
                    radius = 12.dp,
                    color = MaterialTheme.colorScheme.surfaceContainerLow,
                    border = BorderStroke(
                        width = 1.dp,
                        color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f),
                    ),
                ) {
                    RustColumn(
                        modifier = Modifier.padding(12.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        val count = entry.textCharCount
                        val opId = entry.diagnosticOpId
                        val metadata = RustUi.page(33, intArrayOf(
                            (entry.direction == HistoryDirection.OUTGOING).bit(), (entry.contentType == HistoryContentType.TEXT).bit(),
                            (count != null).bit(), (!opId.isNullOrBlank() && onOpenDiagnostics != null).bit(),
                        ))
                        for (row in metadata) when (row) {
                            0 -> DetailMetaLine("arrow_upward", stringResource(R.string.history_detail_sent_to), peerDisplayName)
                            1 -> DetailMetaLine("arrow_downward", stringResource(R.string.history_detail_received_from), peerDisplayName)
                            2, 3 -> {
                                val size = TransferFormatting.formatBytes(entry.dataSizeBytes)
                                val value = if (row == 2 && count != null) {
                                    val chars = remember(count) { NumberFormat.getIntegerInstance().format(count) }
                                    size + " · " + pluralStringResource(R.plurals.history_char_count, count, chars)
                                } else size
                                DetailMetaLine("storage", stringResource(R.string.history_detail_size), value)
                            }
                            4 -> RustAssistChip(
                                onClick = { onOpenDiagnostics?.invoke(checkNotNull(opId)) },
                                leadingIcon = { RustIcon("bug_report", null, Modifier.size(16.dp)) },
                                label = { RustText(stringResource(R.string.history_detail_trace_op, checkNotNull(opId))) },
                            )
                        }
                    }
                }

                RustSurface(
                    modifier = Modifier.fillMaxWidth(),
                    radius = 14.dp,
                    color = MaterialTheme.colorScheme.surfaceContainerHigh.copy(alpha = 0.55f),
                ) {
                    RustColumn(
                        modifier = Modifier.padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        RustText(
                            text = stringResource(R.string.history_detail_content),
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        when (entry.contentType) {
                            HistoryContentType.TEXT -> key(entry.id) {
                                // The sheet's window replaces HistoryScreen's LocalClipboard.
                                // Tag native range copies here without treating them as full-text recovery.
                                ProvideAppClipboard {
                                    DetailTextBody(textContent, entry.textPreview, onCopyDisplayedText)
                                }
                            }

                            HistoryContentType.IMAGE -> DetailImageBody(
                                file = entry.filesPayload.firstItem,
                                onPreview = onPrimaryAction,
                            )

                            HistoryContentType.FILE, HistoryContentType.BATCH -> DetailFilesBody(
                                entry = entry,
                                onOpenFileItem = onOpenFileItem,
                            )
                        }
                    }
                }

                InlineModalFeedbackBanner(
                    feedback = inlineFeedback,
                    onDismiss = onDismissInlineFeedback,
                    modifier = Modifier.align(Alignment.CenterHorizontally),
                )

                val downloadCopy = actionPlan.downloadCopy
                val primary = actionPlan.primaryAction
                key(entry.id) {
                    RustActions(actionPlan.buttons.map { button ->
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
                    })
                }
            }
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

@Composable
private fun DetailMetaLine(
    glyph: String,
    label: String,
    value: String,
) {
    RustRow(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RustIcon(
            glyph = glyph,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(16.dp),
        )
        Spacer(modifier = Modifier.width(8.dp))
        RustText(
            text = "$label: ",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        RustText(
            text = value,
            style = MaterialTheme.typography.bodySmall,
            fontWeight = FontWeight.Medium,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun DetailTextBody(
    content: HistoryTextContent?,
    preview: String?,
    onCopyDisplayedText: (HistoryTextContent.Readable) -> Unit,
) {
    val viewport = Modifier.fillMaxWidth().heightIn(max = 260.dp)
    if (content == null) {
        RustRow(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            RustRing(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
            RustText(
                text = stringResource(R.string.history_detail_loading),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        // While loading, a selectable preview would make Select all silently copy a prefix.
        if (preview != null) {
            RustBox(modifier = viewport.rustScroll(rememberScrollState())) { TextBlock(preview) }
        }
        return
    }
    if (content !is HistoryTextContent.Readable) {
        RustText(stringResource(R.string.history_text_unavailable), color = MaterialTheme.colorScheme.error)
        return
    }
    if (content is HistoryTextContent.Partial) {
        RustText(
            text = stringResource(R.string.history_text_partial_detail),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.error,
        )
    }
    val blocks = remember(content.text) { HistoryTextBlocks(content.text) }
    if (blocks.count == 1) {
        RustBox(modifier = viewport.rustScroll(rememberScrollState())) {
            SelectionContainer { TextBlock(content.text) }
        }
        return
    }

    SelectionContainer(modifier = Modifier.withHistoryCopyAction(content, onCopyDisplayedText)) {
        LazyColumn(flingBehavior = RustFling, modifier = viewport) {
            items(blocks.count) { index ->
                TextBlock(remember(blocks, index) { blocks[index] })
            }
        }
    }
}

// Select all only covers composed lazy items. Keep range selection, but route whole-document
// requests through the same snapshot and clipboard failure handling as the detail button.
@Composable
private fun Modifier.withHistoryCopyAction(
    content: HistoryTextContent.Readable,
    onCopyDisplayedText: (HistoryTextContent.Readable) -> Unit,
): Modifier {
    val label = stringResource(
        when (content) {
            is HistoryTextContent.Complete -> R.string.history_action_copy_all
            is HistoryTextContent.Partial -> R.string.history_action_copy_partial
        },
    )
    return this
        .filterTextContextMenuComponents { it.key != TextContextMenuKeys.SelectAllKey }
        .appendTextContextMenuComponents {
            item(key = CopyDisplayedTextKey, label = label) {
                close()
                onCopyDisplayedText(content)
            }
        }
}

private object CopyDisplayedTextKey

@Composable
private fun TextBlock(text: String) {
    RustText(
        selectable = true,
        text = text,
        style = MaterialTheme.typography.bodySmall,
        fontFamily = FontFamily.Monospace,
    )
}

@Composable
private fun DetailImageBody(
    file: HistoryFileItem?,
    onPreview: () -> Unit,
) {
    val context = LocalContext.current
    val uriString = file?.takeIf { it.hasUsableUri }?.locationUri
    var previewBitmap by remember(uriString) {
        mutableStateOf<ImageBitmap?>(
            uriString?.let {
                HistoryThumbnailLoader.getBestCachedThumbnail(it, HistoryThumbnailLoader.DETAIL_PREVIEW_PX)
            },
        )
    }

    LaunchedEffect(uriString) {
        if (uriString != null) {
            HistoryThumbnailLoader.loadThumbnail(
                context = context,
                uriString = uriString,
                targetPx = HistoryThumbnailLoader.DETAIL_PREVIEW_PX,
            )?.let { loaded ->
                previewBitmap = loaded
            }
        }
    }

    RustColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        RustBox(
            modifier = Modifier
                .fillMaxWidth()
                .height(180.dp)
                .clip(RoundedCornerShape(10.dp))
                .rustChrome(Chrome.Page, fill = MaterialTheme.colorScheme.surface)
                .clickable(enabled = uriString != null, onClick = onPreview),
            contentAlignment = Alignment.Center,
        ) {
            val loaded = previewBitmap
            if (loaded != null) {
                Image(
                    bitmap = loaded,
                    contentDescription = file?.name,
                    contentScale = ContentScale.Fit,
                    modifier = Modifier.fillMaxWidth(),
                )
            } else {
                RustIcon(
                    glyph = "image",
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(40.dp),
                )
            }
        }
        if (file != null) {
            RustRow(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                RustText(
                    text = file.name,
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Spacer(modifier = Modifier.width(8.dp))
                RustText(
                    text = TransferFormatting.formatBytes(file.sizeBytes),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (file.uriAccess != HistoryUriAccess.PERSISTENT) {
                RustText(
                    text = stringResource(R.string.history_source_expired_badge),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun DetailFilesBody(
    entry: TransferHistoryEntry,
    onOpenFileItem: (HistoryFileItem) -> Unit,
) {
    val payload = entry.filesPayload
    RustColumn(
        modifier = Modifier
            .fillMaxWidth()
            .heightIn(max = 260.dp)
            .rustScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        payload.items.forEachIndexed { index, fileItem ->
            if (index > 0) {
                RustDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))
            }
            RustRow(
                modifier = Modifier
                    .fillMaxWidth()
                    .clip(RoundedCornerShape(8.dp))
                    .clickable(enabled = !fileItem.isDirectory) { onOpenFileItem(fileItem) }
                    .padding(vertical = 6.dp, horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                RustIcon(
                    glyph = fileGlyph(fileItem),
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(modifier = Modifier.width(10.dp))
                RustColumn(modifier = Modifier.weight(1f)) {
                    RustText(
                        text = fileItem.relativePath,
                        style = MaterialTheme.typography.bodySmall,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    val metaText = buildString {
                        append(
                            if (fileItem.isDirectory) {
                                stringResource(R.string.history_folder_label)
                            } else {
                                TransferFormatting.formatBytes(fileItem.sizeBytes)
                            },
                        )
                        if (!fileItem.isDirectory && fileItem.uriAccess != HistoryUriAccess.PERSISTENT) {
                            append(" · ")
                            append(stringResource(R.string.history_source_expired_badge))
                        }
                    }
                    RustText(
                        text = metaText,
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
        if (payload.omittedItemCount > 0) {
            RustText(
                text = pluralStringResource(
                    R.plurals.history_omitted_items_notice,
                    payload.omittedItemCount,
                    payload.omittedItemCount,
                ),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.primary,
                modifier = Modifier.padding(top = 4.dp),
            )
        }
    }
}
