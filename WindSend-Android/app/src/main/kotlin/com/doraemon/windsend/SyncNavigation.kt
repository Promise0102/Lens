package com.doraemon.windsend

import androidx.activity.ComponentActivity
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import com.doraemon.windsend.runtime.AppGraph
import com.doraemon.windsend.sync.ClipboardSyncController

/** The exiting page can still be visible. Only the currently committed
 * destination gets lifecycle and window-focus events. */
internal class SyncNavigation(
    private val activity: ComponentActivity,
    private val graph: AppGraph,
) : DefaultLifecycleObserver {
    private var selected: String? = null
    private var controller: ClipboardSyncController? = null
    private var committed = false

    init {
        activity.lifecycle.addObserver(this)
    }

    fun bind(deviceId: String?): ClipboardSyncController? {
        if (selected == deviceId && (deviceId == null || controller != null)) return controller
        controller?.onScreenBackgrounded()
        selected = deviceId
        committed = false
        controller = deviceId?.let { graph.clipboardSyncStore.acquire(it) }
        return controller
    }

    fun commit(binding: ClipboardSyncController?) {
        if (committed || binding == null || binding !== controller) return
        committed = true
        if (activity.lifecycle.currentState == Lifecycle.State.RESUMED)
            binding.onScreenResumed(activity.hasWindowFocus())
    }

    fun focusChanged(focused: Boolean) {
        if (committed) controller?.onWindowFocusChanged(focused)
    }

    override fun onResume(owner: LifecycleOwner) {
        if (committed) controller?.onScreenResumed(activity.hasWindowFocus())
    }

    override fun onPause(owner: LifecycleOwner) {
        controller?.onScreenBackgrounded()
    }

    override fun onDestroy(owner: LifecycleOwner) {
        bind(null)
    }
}
