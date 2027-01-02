package com.doraemon.windsend.sync

import android.content.Context
import android.widget.Toast
import com.doraemon.windsend.data.DeviceStoreState
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.runtime.RustRuntime
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

internal data class IslandFileStatus(
    val id: String? = null,
    val connected: Boolean = false,
    val retrying: Boolean = false,
    val background: Boolean = false,
)

/** Main-thread ownership; never starts a service or accesses the clipboard.
 * The explicit background service takes priority over a visible activity. */
internal class IslandFileInbox(
    private val app: Context,
    private val scope: CoroutineScope,
    private val lookup: (String) -> DeviceProfile?,
) {
    private val windows = mutableSetOf<Any>()
    private val target = IslandTarget()
    private var devices = emptyList<DeviceProfile>()
    private var peer: DeviceProfile? = null
    private var receiver: LumaDropReceiver? = null
    private var worker: Job? = null
    private var service: String? = null
    private val status = MutableStateFlow(IslandFileStatus())
    val state = status.asStateFlow()

    fun visible(token: Any, snapshot: DeviceStoreState) {
        windows.add(token)
        devices = (snapshot as? DeviceStoreState.Ready)?.devices.orEmpty()
        reconcile()
    }

    fun hidden(token: Any) {
        windows.remove(token)
        if (windows.isEmpty()) devices = emptyList()
        reconcile()
    }

    fun background(id: String?, connected: Boolean = false) {
        service = id
        reconcile()
        if (id != null) status.value = IslandFileStatus(id, connected, background = true)
    }

    fun select(id: String?) {
        if (service != null) return
        target.choose(id)
        reconcile(force = true)
    }

    private fun reconcile(force: Boolean = false) {
        val next = target.find(devices, windows.isNotEmpty(), service != null)
        val action = RustRuntime.inbox(
            service != null, next != null, next?.matchesDrop(peer) == true, worker?.isActive == true, force,
        )
        if (action == 0) return
        receiver?.close()
        receiver = null
        worker?.cancel()
        worker = null
        peer = next
        if (action == 1) return
        status.value = IslandFileStatus(next?.id)
        if (action != 3) return
        checkNotNull(next)
        val id = next.id
        lateinit var link: LumaDropReceiver
        fun report(block: () -> Unit) {
            scope.launch(Dispatchers.Main.immediate) {
                if (receiver === link && windows.isNotEmpty() && service == null) block()
            }
        }
        link = LumaDropReceiver(
            app,
            { lookup(id)?.takeIf { it.matchesDrop(next) } },
            { report { Toast.makeText(app, "收到文件，已保存到 Lens", Toast.LENGTH_SHORT).show() } },
            { ready -> report { status.value = IslandFileStatus(id, ready) } },
            { _, _ -> },
            filesOnly = true,
            onRetry = { report { status.value = IslandFileStatus(id, retrying = true) } },
        )
        receiver = link
        worker = scope.launch(Dispatchers.IO) { link.run() }
    }
}
