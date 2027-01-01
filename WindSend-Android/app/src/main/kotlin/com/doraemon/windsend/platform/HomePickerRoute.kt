package com.doraemon.windsend.platform

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit

internal enum class PickerContract { Document, Content, Custom, Photos, Tree, MediaContent }
internal enum class PickerAction { Ignore, Launch, Rebind, Failed, Cancel, Files, Folder }
internal data class PickerCall(val id: Int, val contract: PickerContract) {
    val key get() = "home.upload.$id"
}

/** One serialized Rust state for all Home requests. The Activity binds
 * contracts and keeps the original device and diagnostics outside JNI. */
internal class HomePickerRoute(saved: IntArray? = null) {
    private var state = saved?.takeIf { it.size == 3 }?.copyOf() ?: intArrayOf(0, -1, 0)
    fun snapshot() = state.copyOf()

    private fun step(event: Int, value: Int): Pair<PickerAction, PickerCall?> {
        val reply = RustUi.page(61, state + intArrayOf(event, value))
        state = reply.copyOf(3)
        val action = PickerAction.entries[reply[3]]
        return action to if (action == PickerAction.Launch || action == PickerAction.Rebind)
            PickerCall(reply[0], PickerContract.entries[reply[4]]) else null
    }

    fun resume(hasOwner: Boolean) = step(0, hasOwner.bit()).second
    fun result(id: Int, selected: Boolean) = step(if (selected) 4 else 3, id).first

    fun launch(mode: PickerContract, dispatch: (PickerCall) -> Unit): GuardedPickerAttemptOutcome {
        var next = step(1, mode.ordinal)
        var previous: Throwable? = null
        while (next.first == PickerAction.Launch) {
            val call = checkNotNull(next.second)
            when (val attempt = FilePickerLaunchCoordinator.launchGuarded(primary = { dispatch(call) })) {
                is GuardedPickerAttemptOutcome.Launched ->
                    return GuardedPickerAttemptOutcome.Launched(previous != null, previous)
                is GuardedPickerAttemptOutcome.Failed -> {
                    next = step(2, call.id)
                    if (next.first == PickerAction.Failed)
                        return GuardedPickerAttemptOutcome.Failed(attempt.error, previous != null)
                    previous = attempt.error
                }
            }
        }
        return GuardedPickerAttemptOutcome.Failed(IllegalStateException("Picker request unavailable"), false)
    }
}
