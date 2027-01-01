package com.doraemon.windsend.ui.device

import com.doraemon.windsend.ui.rust.RustIcon
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustText
import androidx.compose.runtime.Composable
import android.content.res.Resources
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile

@Composable
internal fun DeviceIcon(device: DeviceProfile) {
    RustIcon(
        glyph = if (device.isRelayOnly) "cloud" else "computer",
        contentDescription = null,
        tint = MaterialTheme.colorScheme.primary,
    )
}

@Composable
internal fun DeviceName(device: DeviceProfile, style: TextStyle = LocalTextStyle.current) {
    // The endpoint can be shared and the only distinguishing part can be a suffix like "(2)".
    // Let Text wrap naturally so short names need neither a second line nor a measurement pass.
    RustText(device.name, style = style)
}

@Composable
internal fun deviceAddressLabel(device: DeviceProfile) = deviceAddressLabel(LocalResources.current, device)

internal fun deviceAddressLabel(resources: Resources, device: DeviceProfile) = when {
    device.isRelayOnly -> resources.getString(R.string.device_subtitle_relay_only, device.displayAuthority)
    device.canUseRelay -> resources.getString(R.string.device_subtitle_with_relay, device.displayAuthority)
    else -> device.displayAuthority
}

@Composable
internal fun DeviceAddress(device: DeviceProfile, style: TextStyle = LocalTextStyle.current) {
    RustText(deviceAddressLabel(device), style = style, maxLines = 1, overflow = TextOverflow.Ellipsis)
}
