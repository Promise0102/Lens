package com.doraemon.windsend.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.transfer.ActiveTransferState
import com.doraemon.windsend.transfer.TransferDirection
import com.doraemon.windsend.transfer.TransferId
import com.doraemon.windsend.transfer.preparationLabel
import com.doraemon.windsend.ui.device.deviceAddressLabel
import com.doraemon.windsend.ui.device.transferLabels
import com.doraemon.windsend.ui.rust.UiAction

@Composable
internal fun LensDialog(c: LensColors, title: String, dismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    Dialog(onDismissRequest = dismiss) {
        Column(
            Modifier.widthIn(max = 440.dp).fillMaxWidth().heightIn(max = 585.dp)
                .lensGlass(c, 26.dp, LensGlass.Floating)
                .padding(horizontal = 15.dp, vertical = 12.dp),
        ) {
            Row(Modifier.fillMaxWidth().padding(start = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(title, color = c.ink, fontWeight = FontWeight.Bold, fontSize = 19.sp,
                    modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                Box(Modifier.size(44.dp).clip(CircleShape).clickable(role = Role.Button,
                    onClickLabel = lensText("关闭", "Close"), onClick = dismiss),
                    contentAlignment = Alignment.Center) { Glyph(Mark.X, c.secondary, 20.dp) }
            }
            Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()), content = content)
        }
    }
}

@Composable
internal fun SheetOption(
    c: LensColors,
    title: String,
    caption: String? = null,
    glyph: Mark? = null,
    tint: Color? = null,
    enabled: Boolean = true,
    chosen: Boolean = false,
    onClick: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 49.dp).clip(RoundedCornerShape(14.dp))
            .background(if (chosen) c.accent.copy(.14f) else Color.Transparent)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 10.dp, vertical = 9.dp).alpha(if (enabled || chosen) 1f else .43f),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (glyph != null) {
            Glyph(glyph, c.secondary, 20.dp)
            Spacer(Modifier.width(12.dp))
        } else if (tint != null) {
            Box(Modifier.size(20.dp).background(tint, CircleShape))
            Spacer(Modifier.width(12.dp))
        }
        Column(Modifier.weight(1f)) {
            Text(title, color = c.ink, fontSize = 16.sp, fontWeight = FontWeight.Medium)
            if (!caption.isNullOrBlank()) Text(caption, color = c.secondary, fontSize = 12.sp, lineHeight = 17.sp)
        }
        if (chosen) Glyph(Mark.Check, c.accent, 19.dp, 2.4f)
    }
}

@Composable
internal fun LensDevicePicker(
    c: LensColors,
    peers: List<DeviceProfile>,
    selected: String?,
    select: (DeviceProfile) -> Unit,
    edit: (DeviceProfile) -> Unit,
    add: () -> Unit,
    manage: () -> Unit,
    dismiss: () -> Unit,
) {
    val res = LocalResources.current
    LensDialog(c, lensText("我的设备", "My devices"), dismiss) {
        peers.forEach { peer ->
            key(peer.id) {
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) {
                        SheetOption(c, peer.name, deviceAddressLabel(res, peer), Mark.Laptop,
                            chosen = selected == peer.id) { select(peer) }
                    }
                    Box(Modifier.size(46.dp).clip(CircleShape).clickable(role = Role.Button,
                        onClickLabel = stringResource(R.string.device_menu_edit), onClick = { edit(peer) }),
                        contentAlignment = Alignment.Center) { Glyph(Mark.Edit, c.secondary, 19.dp) }
                }
            }
        }
        SheetOption(c, stringResource(R.string.home_add_device), glyph = Mark.Plus, onClick = add)
        SheetOption(c, lensText("管理设备与快捷操作", "Device actions"), glyph = Mark.More, onClick = manage)
    }
}

@Composable
internal fun LensMenu(
    c: LensColors,
    title: String,
    items: List<UiAction>,
    swatches: List<String>,
    palette: Boolean,
    dismiss: () -> Unit,
) {
    LensDialog(c, title, dismiss) {
        items.forEachIndexed { index, action ->
            val color = swatches.getOrNull(index)?.toIntOrNull()
            SheetOption(c, action.label, tint = color?.let { Color(it) }, enabled = action.enabled,
                chosen = palette && !action.enabled, onClick = action.tap)
        }
    }
}

@Composable
internal fun ActiveFile(c: LensColors, transfer: ActiveTransferState, cancel: (TransferId) -> Unit) {
    val details = transferLabels(LocalResources.current, transfer)
    val title = if (details.subtitle != 2) stringResource(transfer.preparationLabel) else transfer.currentFileName
    Column(Modifier.fillMaxWidth().padding(top = 12.dp).lensGlass(c, 18.dp)
        .padding(start = 16.dp, end = 10.dp, bottom = 12.dp, top = 6.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Glyph(if (transfer.direction == TransferDirection.DOWNLOAD) Mark.In else Mark.Out, c.ink, 18.dp)
            Column(Modifier.padding(horizontal = 8.dp).weight(1f)) {
                Text(title, color = c.ink, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(listOfNotNull(transfer.deviceName, details.left, details.right)
                    .filter(String::isNotBlank).joinToString(" · "), color = c.secondary,
                    fontSize = 12.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
            Box(Modifier.size(46.dp).clip(CircleShape).clickable(role = Role.Button,
                onClickLabel = stringResource(R.string.transfer_cancel)) { cancel(transfer.transferId) },
                contentAlignment = Alignment.Center) { Glyph(Mark.X, c.ink, 18.dp) }
        }
        details.fraction?.let {
            Box(Modifier.fillMaxWidth().padding(end = 6.dp).height(4.dp).background(c.line, CircleShape)) {
                Box(Modifier.fillMaxWidth(it.coerceIn(0f, 1f)).fillMaxHeight().background(c.accent, CircleShape))
            }
        }
    }
}
