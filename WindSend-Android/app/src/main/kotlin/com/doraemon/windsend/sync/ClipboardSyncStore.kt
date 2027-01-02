package com.doraemon.windsend.sync

import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.runtime.RustRuntime

internal enum class SyncPlacement { CURRENT, COVERED }

internal data class SyncDestination(val deviceId: String, val placement: SyncPlacement)

/** One visit to continuous sync, including any screens opened above it. */
internal class ClipboardSyncPage(initiallyPaused: Boolean = false) {
    @Volatile var isPausedByUser = initiallyPaused
        @Synchronized set(value) {
            field = value
            // Manual timeline copies remain available while paused, but earlier work is retired.
            if (value && clipboardAccess != null) replaceAccess(SyncClipboardVisit())
        }

    @Volatile var clipboardAccess: SyncClipboardVisit? = SyncClipboardVisit()
        private set

    @Synchronized
    fun show(placement: SyncPlacement) {
        when (placement) {
            SyncPlacement.CURRENT -> if (clipboardAccess == null) replaceAccess(SyncClipboardVisit())
            SyncPlacement.COVERED -> replaceAccess(null)
        }
    }

    private fun replaceAccess(next: SyncClipboardVisit?) {
        val previous = clipboardAccess
        clipboardAccess = next
        previous?.end()
    }
}

/**
 * MainActivity owns one working page. Its intent can exist before device hydration
 * or behind a restored history screen, without opening a transport or touching the clipboard.
 */
internal class ClipboardSyncStore(
    private val resolveDevice: (String) -> DeviceProfile?,
    private val createController: (DeviceProfile, ClipboardSyncPage) -> ClipboardSyncController,
) {
    private class Owner(val deviceId: String, val page: ClipboardSyncPage) {
        var controller: ClipboardSyncController? = null
    }

    private var owner: Owner? = null
    private var destinationNow: SyncDestination? = null

    @Synchronized
    fun visibleController(id: String): ClipboardSyncController? =
        owner?.takeIf { it.deviceId == id && destinationNow?.placement == SyncPlacement.CURRENT }?.controller

    /** A read-only lookup for the home indicators. Never creates or resumes a visit. */
    @Synchronized
    fun retainedController(id: String): ClipboardSyncController? =
        owner?.takeIf { it.deviceId == id }?.controller

    @Synchronized
    fun releaseLink(controller: ClipboardSyncController) {
        controller.endBackground()
        val current = owner?.takeIf { it.controller === controller } ?: return
        if (destinationNow == null) {
            owner = null
            current.controller?.dispose()
        } else current.page.show(destinationNow!!.placement)
    }

    val pausedDeviceId: String?
        @Synchronized get() = owner?.takeIf { it.page.isPausedByUser }?.deviceId

    @Synchronized
    fun present(destination: SyncDestination?, restoredPausedDeviceId: String? = null) {
        destinationNow = destination
        val retained = owner?.controller
        val action = RustRuntime.present(
            retained?.background?.value == true, destination != null,
            owner?.deviceId == destination?.deviceId, destination?.placement == SyncPlacement.CURRENT,
        )
        when (action) {
            0 -> return
            1 -> {
                retained?.onScreenBackgrounded()
                return
            }
            2, 5, 6 -> {
                owner?.controller?.dispose()
                owner = destination?.let {
                    Owner(it.deviceId, ClipboardSyncPage(initiallyPaused = it.deviceId == restoredPausedDeviceId))
                }
            }
        }
        if (destination != null) owner?.page?.show(destination.placement)
        if (action == 4 || action == 6) owner?.controller?.onScreenBackgrounded()
    }

    @Synchronized
    fun acquire(deviceId: String): ClipboardSyncController? {
        // RustTransition can still compose the outgoing page after the user exited.
        val current = owner?.takeIf { it.deviceId == deviceId && it.page.clipboardAccess != null } ?: return null
        val profile = resolveDevice(deviceId) ?: return null
        current.controller?.let {
            it.updateDevice(profile)
            return it
        }
        return createController(profile, current.page).also {
            current.controller = it
        }
    }

    @Synchronized
    fun closeForDevice(deviceId: String) {
        if (owner?.deviceId == deviceId) {
            owner?.controller?.dispose()
            owner = null
            destinationNow = null
        }
    }

    @Synchronized
    fun updateDeviceIfActive(profile: DeviceProfile) {
        owner?.controller?.updateDevice(profile)
    }
}
