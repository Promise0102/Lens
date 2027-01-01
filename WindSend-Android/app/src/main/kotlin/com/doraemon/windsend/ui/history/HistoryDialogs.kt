package com.doraemon.windsend.ui.history

import android.content.res.Resources
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.PanelRow
import com.doraemon.windsend.ui.rust.Prompt
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.confirmationPrompt
import com.doraemon.windsend.ui.device.deviceAddressLabel
import androidx.compose.ui.graphics.asImageBitmap
import com.doraemon.windsend.ui.rust.RustFlowRow
import com.doraemon.windsend.ui.rust.RustStackScope
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.previewLayer
import com.doraemon.windsend.ui.rust.RustVisibility
import com.doraemon.windsend.ui.rust.RustSurface
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustRow
import androidx.compose.foundation.Image
import com.doraemon.windsend.ui.rust.Chrome
import com.doraemon.windsend.ui.rust.rustChrome
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import com.doraemon.windsend.ui.rust.RustRing
import com.doraemon.windsend.ui.rust.RustIcon
import com.doraemon.windsend.ui.rust.RustIconButton
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustText
import kotlinx.coroutines.delay
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.doraemon.windsend.R
import com.doraemon.windsend.history.HistoryFileItem
import com.doraemon.windsend.protocol.device.DeviceProfile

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
            HistoryThumbnailLoader.loadFullPreview(context, uriString)?.asImageBitmap()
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

internal fun Resources.resendPrompt(
    devices: List<DeviceProfile>, contentSummary: String,
    onSelectDevice: (DeviceProfile) -> Unit, onDismiss: () -> Unit,
): Prompt {
    val dialog = RustUi.page(34, intArrayOf(0, devices.size, 0))
    if (dialog[0] != 0) {
        val target = devices.first()
        return Prompt(onDismiss, getString(R.string.history_resend_confirm_title, target.name),
            contentSummary, owner = target, actions = listOf(
                UiAction("plain", getString(R.string.common_cancel), tap = onDismiss),
                UiAction("filled", getString(R.string.common_send)) { onSelectDevice(target) },
            ))
    }
    return Prompt(onDismiss, getString(R.string.history_resend_select_device),
        rows = devices.map { device ->
            PanelRow("row", device.name, deviceAddressLabel(this, device),
                if (device.isRelayOnly) "cloud" else "computer",
                actions = listOf(UiAction("main") { onSelectDevice(device) }), owner = device)
        }, actions = listOf(UiAction("plain", getString(R.string.common_cancel), tap = onDismiss)))
}

internal fun Resources.historyPrompt(
    owner: HistoryInteraction, kind: Int, title: Int, message: String, action: Int,
    onDismiss: () -> Unit, pinned: Boolean = false, toggle: () -> Unit = {},
    onConfirm: (Boolean) -> Unit,
): Prompt {
    val controls = RustUi.page(34, intArrayOf(kind, 0, pinned.bit()))
    val rows = if (controls[0] == 0) emptyList() else listOf(
        PanelRow("check", getString(R.string.history_clear_include_pinned), open = pinned,
            actions = listOf(UiAction("main", tap = toggle))),
    )
    return confirmationPrompt(title, message, action, onDismiss, controls[1] != 0, rows, owner) {
        onConfirm(controls[2] != 0)
    }
}
