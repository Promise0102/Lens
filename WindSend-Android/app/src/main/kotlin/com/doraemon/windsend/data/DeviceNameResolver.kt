package com.doraemon.windsend.data

import com.doraemon.windsend.runtime.RustRuntime

/**
 * Pure-JVM device display-name conflict resolver ensuring Quick Pair never produces duplicate
 * device cards while preserving human-readable suffixes (`Desktop (2)`, `Desktop (3)`).
 */
object DeviceNameResolver {
    const val DEFAULT_DEVICE_NAME: String = "Desktop"

    fun nextAvailableName(requestedName: String, existingNames: Collection<String>): String =
        RustRuntime.availableName(requestedName, existingNames.toTypedArray())
}
