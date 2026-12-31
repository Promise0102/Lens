package com.doraemon.windsend.sync

import com.doraemon.windsend.protocol.device.DeviceProfile
import java.net.InetAddress

internal fun dropDomain(filesOnly: Boolean): String =
    if (filesOnly) "LumaDrop/1-files" else "LumaDrop/1"

// Do not resolve arbitrary hosts or discover computers on app launch.
internal fun dropAddress(value: String): InetAddress? {
    val parts = value.trim().split('.')
    if (parts.size != 4) return null
    val octets = IntArray(4)
    for (index in 0..3) {
        val n = parts[index].toIntOrNull() ?: return null
        if (n !in 0..255 || n.toString() != parts[index]) return null
        octets[index] = n
    }
    val a = octets[0]
    val b = octets[1]
    if (!(a == 10 || a == 172 && b in 16..31 || a == 192 && b == 168 || a == 100 && b in 64..127)) return null
    return InetAddress.getByAddress(ByteArray(4) { octets[it].toByte() })
}

internal fun DeviceProfile.canReceiveIslandFiles(): Boolean =
    !onlyUseRelay && dropAddress(ip) != null && trustedCertificatePem.isNotBlank() &&
        secretKeyHex.length == 64 && secretKeyHex.all { it in '0'..'9' || it in 'a'..'f' || it in 'A'..'F' }

internal fun DeviceProfile.matchesDrop(other: DeviceProfile?): Boolean =
    other != null && id == other.id && ip == other.ip && onlyUseRelay == other.onlyUseRelay &&
        secretKeyHex == other.secretKeyHex && trustedCertificatePem == other.trustedCertificatePem

internal class IslandTarget {
    private var selected: String? = null
    private var paused = false
    fun choose(id: String?) {
        selected = id
        paused = id == null
    }
    fun find(devices: List<DeviceProfile>, foreground: Boolean, background: Boolean): DeviceProfile? {
        if (background || !foreground || paused) return null
        val choice = selected
        if (choice != null) {
            val row = devices.firstOrNull { it.id == choice }
            if (row == null) selected = null
            return row?.takeIf { it.canReceiveIslandFiles() }
        }
        return devices.singleOrNull()?.takeIf { it.canReceiveIslandFiles() }
    }
}
