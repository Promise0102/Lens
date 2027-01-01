package com.doraemon.windsend.ui.history

import com.doraemon.windsend.ui.rust.RustFlowRow
import com.doraemon.windsend.ui.rust.RustStackScope
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.previewLayer
import com.doraemon.windsend.ui.rust.RustVisibility
import com.doraemon.windsend.ui.rust.RustSurface
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustRow
import com.doraemon.windsend.ui.rust.RustLabelAction
import androidx.compose.foundation.Image
import com.doraemon.windsend.ui.rust.Chrome
import com.doraemon.windsend.ui.rust.rustChrome
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import com.doraemon.windsend.ui.rust.RustDialog
import com.doraemon.windsend.ui.rust.RustCheck
import com.doraemon.windsend.ui.rust.RustRing
import com.doraemon.windsend.ui.rust.RustIcon
import com.doraemon.windsend.ui.rust.RustIconButton
import com.doraemon.windsend.ui.rust.RustListItem
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustText
import com.doraemon.windsend.ui.rust.RustTextButton
import kotlinx.coroutines.delay
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.doraemon.windsend.R
import com.doraemon.windsend.history.HistoryFileItem
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.ui.device.DeviceAddress
import com.doraemon.windsend.ui.device.DeviceIcon
import com.doraemon.windsend.ui.device.DeviceName

@Composable
internal fun InlineModalFeedbackBanner(
    feedback: InlineModalFeedback?,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val base = remember { RustUi.page(28, intArrayOf(-1))[0].toLong() }
    val timeout = LocalAccessibilityManager.current?.calculateRecommendedTimeoutMillis(
        base, containsText = true, containsControls = true,
    ) ?: base
    LaunchedEffect(feedback?.id, timeout) {
        if (feedback != null) {
            delay(timeout)
            onDismiss()
        }
    }
    val retained = remember { mutableStateOf(feedback) }
    if (feedback != null) retained.value = feedback
    RustVisibility(
        visible = feedback != null,
        modifier = modifier,
    ) {
        retained.value?.let { current ->
            val containerColor = if (current.isError) {
                MaterialTheme.colorScheme.errorContainer
            } else {
                MaterialTheme.colorScheme.inverseSurface
            }
            val contentColor = if (current.isError) {
                MaterialTheme.colorScheme.onErrorContainer
            } else {
                MaterialTheme.colorScheme.inverseOnSurface
            }
            RustSurface(
                radius = 14.dp,
                color = containerColor,
                contentColor = contentColor,
                tonalElevation = 4.dp,
                shadowElevation = 4.dp,
            ) {
                RustText(
                    text = current.message,
                    style = MaterialTheme.typography.bodySmall,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
                )
            }
        }
    }
}

@Composable
internal fun HistoryImagePreviewDialog(
    file: HistoryFileItem,
    inlineFeedback: InlineModalFeedback?,
    onDismissInlineFeedback: () -> Unit,
    onCopyImage: () -> Unit,
    onShare: () -> Unit,
    onOpenExternally: () -> Unit,
    onDismiss: () -> Unit,
) {
    val context = LocalContext.current
    val uriString = file.locationUri
    var bitmap by remember(uriString) { mutableStateOf<ImageBitmap?>(null) }
    var loading by remember(uriString) { mutableStateOf(true) }

    LaunchedEffect(uriString) {
        loading = true
        bitmap = if (!uriString.isNullOrBlank()) {
            HistoryThumbnailLoader.loadFullPreview(context, uriString)
        } else {
            null
        }
        loading = false
    }

    ImagePreviewDialog(
        identity = uriString, bitmap = bitmap, loading = loading,
        title = file.name, description = file.name, unavailable = R.string.history_file_unavailable,
        inlineFeedback = inlineFeedback, onDismissInlineFeedback = onDismissInlineFeedback,
        onCopy = onCopyImage, onExport = onShare, onOpen = onOpenExternally, onDismiss = onDismiss,
    )
}

private enum class PreviewItem(val glyph: String = "", val label: Int = 0) {
    Close("close", R.string.common_close),
    Title,
    Copy("content_copy", R.string.history_action_copy),
    CopySync("content_copy", R.string.sync_action_copy_to_clipboard),
    Share("share", R.string.history_action_share),
    Open("open_in_new", R.string.history_action_open),
    Save("download", R.string.sync_action_save_image),
}

@Composable
internal fun ImagePreviewDialog(
    identity: Any?, bitmap: ImageBitmap?, loading: Boolean,
    title: String, description: String, unavailable: Int,
    inlineFeedback: InlineModalFeedback?, onDismissInlineFeedback: () -> Unit,
    onCopy: () -> Unit, onExport: () -> Unit, onOpen: (() -> Unit)?, onDismiss: () -> Unit,
) {
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        val layout = RustUi.page(34, intArrayOf(
            (onOpen != null).bit(), loading.bit(), (bitmap != null).bit(),
            LocalWindowInfo.current.containerDpSize.width.value.toInt(), (LocalDensity.current.fontScale * 1000).toInt(),
        ))
        @Composable
        fun Title(modifier: Modifier) {
            RustText(title, modifier = modifier, style = MaterialTheme.typography.titleSmall,
                maxLines = 1, overflow = TextOverflow.Ellipsis, color = Color.White)
        }
        val toolbar: @Composable RustStackScope.() -> Unit = {
            for (id in layout.drop(2)) {
                val item = PreviewItem.entries[id]
                if (item == PreviewItem.Title) Title(Modifier.weight(1f))
                else {
                    val enabled = item == PreviewItem.Close || layout[0] == 1
                    val action = when (item) {
                        PreviewItem.Close -> onDismiss
                        PreviewItem.Share, PreviewItem.Save -> onExport
                        PreviewItem.Open -> checkNotNull(onOpen)
                        PreviewItem.Copy, PreviewItem.CopySync -> onCopy
                        PreviewItem.Title -> error("Title cannot receive clicks")
                    }
                    RustIconButton(onClick = action, enabled = enabled) {
                        RustIcon(item.glyph, stringResource(item.label),
                            tint = Color.White.copy(alpha = if (enabled) 1f else 0.35f))
                    }
                }
            }
        }
        RustBox(Modifier.fillMaxSize().rustChrome(Chrome.Page, fill = Color.Black)) {
            RustBox(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                when (layout[0]) {
                    0 -> RustRing(color = Color.White)
                    1 -> Image(
                        bitmap = checkNotNull(bitmap), contentDescription = description,
                        contentScale = ContentScale.Fit, modifier = previewLayer(identity, bitmap),
                    )
                    else -> RustColumn(
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.padding(24.dp),
                    ) {
                        RustIcon("image", null, Modifier.size(48.dp), tint = Color.White.copy(alpha = 0.7f))
                        RustText(stringResource(unavailable), style = MaterialTheme.typography.bodyMedium,
                            color = Color.White.copy(alpha = 0.85f))
                    }
                }
            }

            // The banner follows the measured toolbar, even if it wraps.
            RustColumn(Modifier.fillMaxWidth().statusBarsPadding(), horizontalAlignment = Alignment.CenterHorizontally) {
                val bar = Modifier.fillMaxWidth().rustChrome(Chrome.Page, fill = Color.Black.copy(alpha = 0.55f))
                    .padding(horizontal = 8.dp, vertical = 6.dp)
                if (layout[1] != 0) RustColumn(bar) {
                    Title(Modifier.padding(horizontal = 8.dp))
                    RustFlowRow(Modifier.fillMaxWidth(), Arrangement.spacedBy(0.dp),
                        Arrangement.spacedBy(0.dp), content = toolbar)
                } else RustRow(bar, verticalAlignment = Alignment.CenterVertically, content = toolbar)
                InlineModalFeedbackBanner(
                    feedback = inlineFeedback, onDismiss = onDismissInlineFeedback,
                    modifier = Modifier.padding(top = 8.dp, start = 16.dp, end = 16.dp),
                )
            }
        }
    }
}

@Composable
internal fun HistoryResendDeviceDialog(
    devices: List<DeviceProfile>,
    contentSummary: String,
    onSelectDevice: (DeviceProfile) -> Unit,
    onDismiss: () -> Unit,
) {
    val dialog = RustUi.page(34, intArrayOf(0, devices.size, 0))
    if (dialog[0] != 0) {
        val target = devices.first()
        RustDialog(
            onDismissRequest = onDismiss,
            title = { RustText(stringResource(R.string.history_resend_confirm_title, target.name)) },
            text = {
                RustText(
                    text = contentSummary,
                    maxLines = dialog[1],
                    overflow = TextOverflow.Ellipsis,
                )
            },
            dismissButton = {
                RustLabelAction(stringResource(R.string.common_cancel), onClick = onDismiss)
            },
            confirmButton = {
                RustLabelAction(stringResource(R.string.common_send), style = "filled", onClick = { onSelectDevice(target) })
            },
        )
        return
    }

    RustDialog(
        onDismissRequest = onDismiss,
        title = { RustText(stringResource(R.string.history_resend_select_device)) },
        text = {
            RustColumn(
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                devices.forEach { device ->
                    RustListItem(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(12.dp))
                            .clickable { onSelectDevice(device) },
                        leadingContent = { DeviceIcon(device) },
                        headlineContent = { DeviceName(device) },
                        supportingContent = { DeviceAddress(device) },
                    )
                }
            }
        },
        confirmButton = {
            RustLabelAction(stringResource(R.string.common_cancel), onClick = onDismiss)
        },
    )
}

@Composable
internal fun HistoryDeleteConfirmDialog(onConfirm: () -> Unit, onDismiss: () -> Unit) =
    HistoryConfirmation(1, R.string.history_delete_title, stringResource(R.string.history_delete_message),
        R.string.common_delete, onDismiss) { onConfirm() }

@Composable
internal fun HistoryCleanupConfirmDialog(
    maxDays: Int,
    maxCount: Int,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    val resources = LocalResources.current
    val message = stringResource(R.string.history_cleanup_message,
        formatRetentionDays(resources, maxDays), formatRetentionCount(resources, maxCount))
    HistoryConfirmation(2, R.string.history_cleanup_title, message,
        R.string.history_cleanup_confirm, onDismiss) { onConfirm() }
}

@Composable
internal fun HistoryClearConfirmDialog(
    onConfirm: (includePinned: Boolean) -> Unit,
    onDismiss: () -> Unit,
) = HistoryConfirmation(3, R.string.history_clear_title, stringResource(R.string.history_clear_message),
    R.string.common_clear, onDismiss, onConfirm)

@Composable
private fun HistoryConfirmation(
    kind: Int, title: Int, message: String, action: Int, onDismiss: () -> Unit, onConfirm: (Boolean) -> Unit,
) {
    var includePinned by remember(kind) { mutableStateOf(false) }
    val controls = RustUi.page(34, intArrayOf(kind, 0, includePinned.bit()))
    RustDialog(
        onDismissRequest = onDismiss,
        title = { RustText(stringResource(title)) },
        text = {
            RustColumn(
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                RustText(message)
                if (controls[0] != 0) RustRow(
                    modifier = Modifier.fillMaxWidth().clip(RoundedCornerShape(8.dp))
                        .toggleable(includePinned, role = Role.Checkbox) { includePinned = it }
                        .padding(vertical = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    RustCheck(checked = includePinned, onCheckedChange = null)
                    Spacer(modifier = Modifier.width(6.dp))
                    RustText(stringResource(R.string.history_clear_include_pinned), style = MaterialTheme.typography.bodyMedium)
                }
            }
        },
        dismissButton = { RustLabelAction(stringResource(R.string.common_cancel), onClick = onDismiss) },
        confirmButton = {
            val confirm = { onConfirm(controls[2] != 0) }
            if (controls[1] != 0) RustTextButton(onClick = confirm) {
                RustText(stringResource(action), color = MaterialTheme.colorScheme.error)
            } else RustLabelAction(stringResource(action), style = "filled", onClick = confirm)
        },
    )
}
