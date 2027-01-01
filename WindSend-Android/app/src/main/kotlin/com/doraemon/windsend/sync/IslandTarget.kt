package com.doraemon.windsend.sync

import com.doraemon.windsend.protocol.device.DeviceProfile
import java.net.InetAddress

// Rust accepts only canonical private IPv4 literals. Do not resolve names here.
internal fun DeviceProfile.dropAddress(): InetAddress? {
    val key = secretKeyHex.toByteArray()
    return try {
        DropProtocol.pairedAddress(ip.toByteArray(), onlyUseRelay, trustedCertificatePem.isNotBlank(), key)
            ?.let { InetAddress.getByAddress(it) }
    } finally {
        key.fill(0)
    }
}

internal fun DeviceProfile.canReceiveIslandFiles(): Boolean = dropAddress() != null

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
        val choice = selected
        val index = DropProtocol.target(
            foreground, background, paused, devices.size, choice != null,
            choice?.let { id -> devices.indexOfFirst { it.id == id } } ?: -1,
        )
        if (index == DropProtocol.DROPPED_TARGET) selected = null
        return devices.getOrNull(index)?.takeIf { it.canReceiveIslandFiles() }
    }
}
