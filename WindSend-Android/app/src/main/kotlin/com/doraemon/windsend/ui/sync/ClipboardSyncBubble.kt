package com.doraemon.windsend.ui.sync

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.sync.ClipboardPayload
import com.doraemon.windsend.sync.ClipboardSyncTimelineItem
import com.doraemon.windsend.ui.history.InlineModalFeedback
import com.doraemon.windsend.ui.history.ImagePreviewDialog

@Composable
internal fun ClipboardSyncImagePreviewDialog(
    item: ClipboardSyncTimelineItem.EventItem,
    inlineFeedback: InlineModalFeedback?,
    onDismissInlineFeedback: () -> Unit,
    onCopyImage: () -> Unit,
    onSaveImage: () -> Unit,
    onDismiss: () -> Unit,
) {
    val resources = LocalResources.current
    val imagePayload = item.payload as? ClipboardPayload.ImagePng
    var bitmap by remember(item.id) { mutableStateOf<ImageBitmap?>(null) }
    var loading by remember(item.id) { mutableStateOf(true) }

    LaunchedEffect(item.id, imagePayload) {
        loading = true
        bitmap = imagePayload?.let { decodeSyncImageBitmap(it.bytes, FULL_PREVIEW_MAX_PX) }
        loading = false
    }

    ImagePreviewDialog(
        identity = item.id, bitmap = bitmap, loading = loading,
        title = ClipboardSyncFormatting.formatImageSizeKb(resources, item.byteSize),
        description = stringResource(R.string.history_type_image), unavailable = R.string.sync_image_evicted_hint,
        inlineFeedback = inlineFeedback, onDismissInlineFeedback = onDismissInlineFeedback,
        onCopy = onCopyImage, onExport = onSaveImage, onOpen = null, onDismiss = onDismiss,
    )
}

private const val FULL_PREVIEW_MAX_PX: Int = 2048
