package com.doraemon.windsend.shortcut

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.RustActions
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustRow
import android.content.ActivityNotFoundException
import android.graphics.Bitmap
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import com.doraemon.windsend.ui.rust.RustRing
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.transfer.TransferDirection
import kotlinx.coroutines.launch

// Android shows only the inner 72dp of the 108dp adaptive icon canvas.
private const val PREVIEW_ZOOM = 108f / 72f
private const val MAX_LABEL_LENGTH = 40

@Composable
internal fun ShortcutEditor(
    shortcuts: LauncherShortcuts,
    shortcut: ClipboardShortcut,
    deviceName: String?,
    pinned: ShortcutAppearance?,
    busy: Boolean,
    setBusy: (Boolean) -> Unit,
    onPublished: () -> Unit,
) {
    val direction = shortcut.direction
    val defaults = ShortcutAppearance.default(direction)
    val initial = pinned ?: defaults
    val defaultLabel = LocalContext.current.shortcutLabel(shortcut, deviceName)
    var name by rememberSaveable { mutableStateOf(initial.customName.orEmpty()) }
    var rgb by rememberSaveable { mutableStateOf(initial.background.rgbHex()) }
    var iconKey by rememberSaveable { mutableStateOf(initial.artwork.key) }
    var showHex by rememberSaveable { mutableStateOf(false) }
    val style = ShortcutAppearance.restore(direction, name, rgb, iconKey)
    val validColor = parseShortcutColor(rgb) != null
    val scope = rememberCoroutineScope()
    var feedback by remember(style, validColor) { mutableStateOf<Int?>(null) }
    var bitmap by remember(style.background, style.artwork) { mutableStateOf<Bitmap?>(null) }
    var missing by remember(style.artwork) { mutableStateOf(false) }
    LaunchedEffect(shortcuts, style.background, style.artwork) {
        bitmap = shortcuts.preview(style.background, style.artwork)
        missing = bitmap == null
    }
    val picker = rememberLauncherForActivityResult(PickVisualMedia()) { uri ->
        if (uri != null) scope.launch {
            setBusy(true)
            try {
                val photo = shortcuts.importPhoto(uri)
                if (photo == null) feedback = R.string.shortcut_image_failed else iconKey = photo.key
            } finally {
                setBusy(false)
            }
        }
    }

    ShortcutPreview(bitmap, LocalContext.current.shortcutLabel(shortcut, deviceName, style), direction, missing)
    ShortcutNameField(name, R.string.shortcut_name, defaultLabel, MAX_LABEL_LENGTH, !busy) { name = it }
    ColorChoices(rgb, { rgb = it }, showHex, { showHex = it }, enabled = !busy)
    ArtworkChoices(
        selected = style.artwork,
        onSelect = { iconKey = it.key },
        onPickPhoto = {
            try {
                picker.launch(PickVisualMediaRequest(PickVisualMedia.ImageOnly))
            } catch (_: ActivityNotFoundException) {
                feedback = R.string.shortcut_image_failed
            }
        },
        enabled = !busy,
    )
    val message = if (missing) R.string.shortcut_image_failed else feedback
    if (message != null) {
        RustText(
            stringResource(message),
            color = if (message == R.string.shortcut_saved) MaterialTheme.colorScheme.primary
            else MaterialTheme.colorScheme.error,
            modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        )
    }
    val controls = RustUi.page(30, intArrayOf(
        busy.bit(), validColor.bit(), (bitmap != null).bit(), (pinned != null).bit(),
        (style == pinned).bit(), (style != defaults).bit(), name.isNotEmpty().bit(), showHex.bit(),
    ))
    val action = when (controls[2]) {
        0 -> R.string.shortcut_add
        1 -> R.string.shortcut_pinned
        else -> R.string.shortcut_save
    }
    RustActions(listOf(
        UiAction("outline", stringResource(R.string.shortcut_reset), enabled = controls[0] != 0) {
            name = ""
            rgb = defaults.background.rgbHex()
            iconKey = defaults.artwork.key
            showHex = false
            feedback = null
        },
        UiAction("filled", stringResource(action), enabled = controls[1] != 0) {
            scope.launch {
                setBusy(true)
                try {
                    feedback = when (shortcuts.publish(shortcut, deviceName, style)) {
                        PublishResult.REQUESTED -> null
                        PublishResult.UPDATED -> R.string.shortcut_saved
                        PublishResult.REJECTED -> if (pinned == null) R.string.shortcut_pin_failed
                        else R.string.shortcut_save_failed
                    }
                    onPublished()
                } finally {
                    setBusy(false)
                }
            }
        },
    ))
}

@Composable
private fun ShortcutPreview(bitmap: Bitmap?, label: String, direction: TransferDirection, missing: Boolean) {
    RustRow(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        RustBox(Modifier.size(64.dp).clip(CircleShape), contentAlignment = Alignment.Center) {
            if (bitmap != null) {
                Image(
                    bitmap.asImageBitmap(),
                    contentDescription = null,
                    modifier = Modifier.size(64.dp).graphicsLayer(scaleX = PREVIEW_ZOOM, scaleY = PREVIEW_ZOOM),
                )
            } else if (!missing) RustRing()
        }
        RustColumn {
            RustText(label, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            val hint = if (direction == TransferDirection.UPLOAD) R.string.shortcut_upload_hint
            else R.string.shortcut_download_hint
            RustText(stringResource(hint), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
