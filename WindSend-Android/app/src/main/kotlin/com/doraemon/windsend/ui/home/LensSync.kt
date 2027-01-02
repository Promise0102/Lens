package com.doraemon.windsend.ui.home

import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalResources
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.runtime.AppGraph
import com.doraemon.windsend.sync.ClipboardSyncController
import com.doraemon.windsend.sync.ClipboardSyncUiState
import com.doraemon.windsend.ui.rust.ShowPrompt
import com.doraemon.windsend.ui.rust.confirmationPrompt
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged

internal data class LensSync(
    val clipboard: Boolean,
    val background: Boolean,
    val onClipboard: () -> Unit,
    val onBackground: () -> Unit,
)

// Only expose the running flags and session identity to the home screen.
private data class LinkState(val session: String, val running: Boolean, val background: Boolean)

private fun linkState(state: ClipboardSyncUiState, background: Boolean) =
    LinkState(state.sessionId, state.isRunning, background)

private fun ClipboardSyncController.snapshot() = linkState(uiState.value, background.value)

private enum class Confirm(val title: Int, val message: Int, val action: Int) {
    Pause(R.string.lens_sync_pause_title, R.string.lens_sync_pause_message, R.string.lens_sync_pause),
    Stop(R.string.lens_sync_stop_title, R.string.lens_sync_stop_message, R.string.lens_sync_stop),
}

@Composable
internal fun rememberLensSync(
    graph: AppGraph,
    device: DeviceProfile?,
    active: Boolean,
    onOpenClipboardSync: (String) -> Unit,
): LensSync {
    val id = device?.id
    val selected by rememberUpdatedState(id.takeIf { active })
    val open by rememberUpdatedState(onOpenClipboardSync)
    val inbox by graph.islandInbox.state.collectAsState()
    // A connected foreground file receiver does not imply clipboard access.
    val owner = inbox.id?.takeIf { inbox.background }
    val controller = owner?.let { graph.clipboardSyncStore.retainedController(it) }
    val state = if (controller == null) null else key(controller) {
        remember(controller) {
            combine(controller.uiState, controller.background) { ui, enabled -> linkState(ui, enabled) }
                .distinctUntilChanged()
        }.collectAsState(initial = controller.snapshot()).value
    }
    val background = id != null && id == owner && state?.background == true
    val clipboard = background && state.running
    var pending by remember(active, id, owner, controller, state) { mutableStateOf<Confirm?>(null) }

    // A recycled view or a late dialog result must never affect a replacement connection.
    fun current(): Boolean {
        if (id == null || selected != id || graph.deviceRepository.findById(id) == null) return false
        val live = graph.islandInbox.state.value
        if (owner == null) return !live.background
        return live.background && live.id == owner && controller != null &&
            graph.clipboardSyncStore.retainedController(owner) === controller &&
            controller.background.value && controller.snapshot() == state
    }
    fun choose(action: Confirm) {
        if (id == null || !current()) return
        when {
            action == Confirm.Pause && clipboard -> pending = action
            action == Confirm.Stop && background -> pending = action
            else -> open(id) // The sync page owns foreground access and background consent.
        }
    }
    val request = pending
    if (request != null && active && controller != null) {
        val res = LocalResources.current
        ShowPrompt(res.confirmationPrompt(
            request.title, res.getString(request.message), request.action,
            dismiss = { pending = null }, owner = controller,
        ) {
            if (pending == request && current()) {
                pending = null
                when (request) {
                    Confirm.Pause -> controller.toggleRunning(false)
                    Confirm.Stop -> controller.endBackground()
                }
            }
        })
    }
    return LensSync(clipboard, background, { choose(Confirm.Pause) }, { choose(Confirm.Stop) })
}
