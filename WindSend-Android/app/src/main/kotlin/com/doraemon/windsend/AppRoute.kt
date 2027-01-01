package com.doraemon.windsend

import com.doraemon.windsend.sync.SyncDestination
import com.doraemon.windsend.sync.SyncPlacement
import com.doraemon.windsend.ui.rust.RustUi

/** A task has one working page. History and diagnostics can each cover it once. */
internal sealed interface AppRoute {
    sealed interface Page : AppRoute
    sealed interface BackupParent : Page
    data object Home : BackupParent
    data object Settings : BackupParent
    data class Backup(val returnPage: BackupParent = Settings) : Page
    data object DeviceSort : Page
    data class DeviceSettings(val deviceId: String) : Page
    data class CertificateDetail(val deviceId: String) : Page
    data class TextComposer(val deviceId: String) : Page
    data class ClipboardSync(val deviceId: String) : Page

    data class TransferHistory(val returnRoute: AppRoute, val incomingOpId: String? = null) : AppRoute
    data class Diagnostics(val returnRoute: AppRoute, val pendingQuery: String? = null) : AppRoute

    val page: Page
        get() = when (this) {
            is Page -> this
            is TransferHistory -> returnRoute.page
            is Diagnostics -> returnRoute.page
        }

    val syncDestination: SyncDestination?
        get() = (page as? ClipboardSync)?.let {
            SyncDestination(it.deviceId, if (this is ClipboardSync) SyncPlacement.CURRENT else SyncPlacement.COVERED)
        }

    fun openHistory(opId: String? = null) = change(HISTORY, opId) as TransferHistory
    fun openDiagnostics(query: String? = "") = change(DIAGNOSTICS, query) as Diagnostics
    fun parent(): AppRoute = change(BACK, null)
    fun depth(): Int = RustUi.navigate(STACK or stack(), DEPTH)

    // Only screen tags cross JNI. Device IDs and pending requests remain with
    // the Android saved-state owner, including empty requests and embedded ':'.
    fun stack(): Int = when (this) {
        Home -> 0
        Settings -> 1
        is Backup -> if (returnPage == Home) 2 else 3
        DeviceSort -> 4
        is DeviceSettings -> 5
        is CertificateDetail -> 6
        is TextComposer -> 7
        is ClipboardSync -> 8
        is TransferHistory -> (returnRoute.stack() shl 4) or 9
        is Diagnostics -> (returnRoute.stack() shl 4) or 10
    }

    private fun change(action: Int, request: String?): AppRoute =
        bind(RustUi.navigate(STACK or stack(), action), device(page), request)

    private fun device(route: AppRoute = this) = when (route) {
        is DeviceSettings -> route.deviceId
        is CertificateDetail -> route.deviceId
        is TextComposer -> route.deviceId
        is ClipboardSync -> route.deviceId
        else -> null
    }

    fun stateKey() = KEYS[stack() and 15] + (device()?.let { ":$it" } ?: "")

    fun save(): List<String> = when (this) {
        is Page -> listOf(stateKey())
        is TransferHistory -> returnRoute.save() + savedScreen(incomingOpId)
        is Diagnostics -> returnRoute.save() + savedScreen(pendingQuery)
    }

    private fun savedScreen(request: String?) = stateKey() + (request?.let { ":$it" } ?: "")

    companion object {
        private val KEYS = listOf("home", "settings", "backup:home", "backup", "device_sort",
            "device_settings", "cert_detail", "text_composer", "clipboard_sync", "transfer_history", "diagnostics")

        fun restore(saved: List<String>): AppRoute {
            val path = RustUi.page(54, IntArray(saved.size) { index ->
                val key = saved[index]
                KEYS.indexOf(if (key == "backup:home") key else key.substringBefore(':'))
            })
            val request = saved.getOrNull(path[1])?.takeIf { ':' in it }?.substringAfter(':')
            return bind(path[0], saved.firstOrNull()?.substringAfter(':', ""), request)
        }

        private fun bind(path: Int, device: String?, request: String?): AppRoute = when (path and 15) {
            1 -> Settings
            2 -> Backup(Home)
            3 -> Backup(Settings)
            4 -> DeviceSort
            5 -> DeviceSettings(device.orEmpty())
            6 -> CertificateDetail(device.orEmpty())
            7 -> TextComposer(device.orEmpty())
            8 -> ClipboardSync(device.orEmpty())
            9 -> TransferHistory(bind(path ushr 4, device, null), request)
            10 -> Diagnostics(bind(path ushr 4, device, null), request)
            else -> Home
        }
    }
}

private const val BACK = 0
private const val HISTORY = 3
private const val DIAGNOSTICS = 4
private const val DEPTH = 7
private const val STACK = 0x1000
