package com.doraemon.windsend

import androidx.lifecycle.ViewModel
import com.doraemon.windsend.runtime.AppGraph
import com.doraemon.windsend.ui.backup.BackupSession
import com.doraemon.windsend.ui.device.DraftSnapshot
import com.doraemon.windsend.ui.home.FeedbackSession
import com.doraemon.windsend.ui.home.MainActionSession

/** Retain operations, not an Activity, window, editor or launcher. */
internal class MainWindowState(private val graph: AppGraph) : ViewModel() {
    val detachedDrafts = mutableMapOf<String, DraftSnapshot>()
    private var backup: BackupSession? = null
    private var owner = 0
    private var visibility = 0

    fun bindBackup(source: Int, mode: Int): BackupSession? {
        if (source == owner && mode == visibility) return backup
        if (source != owner) {
            backup?.close()
            backup = if (source == 0) null else BackupSession(graph.backups, graph.diagnostics)
            owner = source
        }
        visibility = mode
        backup?.setRouteForeground(mode == 2)
        return backup
    }

    val results = FeedbackSession(graph.diagnostics, graph.copyRecovery)
    val actions = MainActionSession(
        diagnostics = graph.diagnostics,
        copy = { graph.deviceOperations.copyFromDevice(it) },
        push = { graph.deviceOperations.pushCurrentClipboard(it) },
        swap = { graph.deviceOperations.syncClipboardWithDevice(it) },
        ping = { graph.deviceOperations.pingDevice(it) },
        onResult = results::post,
    )

    override fun onCleared() {
        backup?.close()
        detachedDrafts.clear()
        actions.close()
        results.close()
    }
}
