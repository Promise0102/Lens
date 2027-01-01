package com.doraemon.windsend.backup

import com.doraemon.windsend.data.DeviceRestoreBase
import com.doraemon.windsend.data.DeviceStoreState
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.runtime.PortableSettings
import com.doraemon.windsend.runtime.PullSyncTarget
import com.doraemon.windsend.runtime.RustRuntime

internal enum class ConflictPolicy { SKIP, UPDATE }

internal data class RestoreSelection(
    val ids: Set<String>,
    val includeSettings: Boolean,
    val conflicts: ConflictPolicy = ConflictPolicy.SKIP,
) {
    constructor(backup: BackupContents) : this(backup.devices.mapTo(mutableSetOf()) { it.id }, backup.settings != null)
}

internal data class RestorePlan(
    val base: DeviceRestoreBase,
    val devices: List<DeviceProfile>,
    val settings: PortableSettings?,
    val matches: Map<String, DeviceProfile>,
    val renamed: Map<String, String>,
    val updated: List<DeviceProfile>,
    val skipped: Int,
) {
    val originalCount: Int get() = (base as? DeviceRestoreBase.Reviewed)?.devices?.size ?: 0
    val added: Int get() = devices.size - originalCount
    val hasDeviceChanges: Boolean get() = added > 0 || updated.isNotEmpty()
    val canApply: Boolean get() = hasDeviceChanges || settings != null
}

internal fun BackupContents.plan(state: DeviceStoreState.Settled, selection: RestoreSelection): RestorePlan {
    val base = when (state) {
        is DeviceStoreState.Ready -> DeviceRestoreBase.Reviewed(state.devices)
        DeviceStoreState.Failed -> DeviceRestoreBase.ReplaceUnreadable
    }
    return plan(base, selection)
}

internal fun BackupContents.plan(local: List<DeviceProfile>, selection: RestoreSelection): RestorePlan =
    plan(DeviceRestoreBase.Reviewed(local), selection)

internal fun BackupContents.plan(base: DeviceRestoreBase, selection: RestoreSelection): RestorePlan {
    val local = (base as? DeviceRestoreBase.Reviewed)?.devices.orEmpty()
    // Group by credentials only within this preview. Rust resolves exact
    // identities before aliases without receiving keys or certificate bytes.
    val peers = local + devices
    val groups = mutableMapOf<Pair<String, String>, Int>()
    val fields = Array(peers.size * 2) { "" }
    val meta = IntArray(local.size + devices.size * 2)
    peers.forEachIndexed { index, device ->
        fields[2 * index] = device.id
        fields[2 * index + 1] = device.name
        val key = device.secretKeyHex.lowercase() to device.trustedCertificatePem.trim()
        val group = groups.getOrPut(key) { groups.size }
        if (index < local.size) {
            meta[index] = group
        } else {
            val position = local.size + (index - local.size) * 2
            meta[position] = group
            meta[position + 1] = if (device.id in selection.ids) 1 else 0
        }
    }
    val prefs = settings?.takeIf { selection.includeSettings }
    val requested = prefs?.pullTarget
    // Distinguish an omitted policy (-2) from a missing/disabled recipient (-1).
    val target = intArrayOf(
        requested?.recipientIndex(devices) ?: -2,
        if (requested == PullSyncTarget.FirstDevice) 1 else 0,
        selection.ids.size,
    )
    val names = RustRuntime.restorePlan(fields, local.size, meta, selection.conflicts == ConflictPolicy.UPDATE, target)
    val result = local.toMutableList()
    val matches = mutableMapOf<String, DeviceProfile>()
    val renamed = mutableMapOf<String, String>()
    val updated = mutableListOf<DeviceProfile>()
    var skipped = 0
    devices.forEachIndexed { i, source ->
        val existing = meta[local.size + 2 * i]
        if (existing >= 0) matches[source.id] = local[existing]
        when (meta[local.size + 2 * i + 1]) {
            0 -> return@forEachIndexed
            1 -> {
                skipped++
                return@forEachIndexed
            }
            2 -> result.add(source.copy(name = names[i]))
            3 -> {
                val replacement = source.copy(id = local[existing].id, name = names[i])
                result[existing] = replacement
                updated.add(replacement)
            }
            else -> error("Invalid restore action")
        }
        if (names[i] != source.name) renamed[source.id] = names[i]
    }

    val restored = prefs?.withTarget(
        when (val decision = target[0]) {
            -3 -> null // Preserve destination settings.
            -2 -> PullSyncTarget.FirstDevice
            -1 -> PullSyncTarget.Disabled
            else -> PullSyncTarget.Specific(result[decision].id)
        },
    )
    return RestorePlan(base, result, restored, matches, renamed, updated, skipped)
}
