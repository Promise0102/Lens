package com.doraemon.windsend.ui.device

import android.content.res.Resources
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile

internal fun deviceAddressLabel(resources: Resources, device: DeviceProfile) = when {
    device.isRelayOnly -> resources.getString(R.string.device_subtitle_relay_only, device.displayAuthority)
    device.canUseRelay -> resources.getString(R.string.device_subtitle_with_relay, device.displayAuthority)
    else -> device.displayAuthority
}
