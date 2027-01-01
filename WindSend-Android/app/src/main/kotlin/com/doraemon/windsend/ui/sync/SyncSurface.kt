package com.doraemon.windsend.ui.sync

import com.doraemon.windsend.sync.ClipboardSyncUiPhase
import com.doraemon.windsend.sync.ClipboardSyncUiState
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit

/** Route 81 only receives flags. Ownership, clipboard data and permission
 * results stay on Android. No state transition grants read access. */
internal class SyncSurface private constructor(
    val tint: Int, val link: Int, private val operations: Int,
) {
    val toggle get() = operations and 1 != 0
    val diagnose get() = operations and 2 != 0
    val edit get() = operations and 4 != 0
    val send get() = operations and 8 != 0
    val changeLink get() = operations and 16 != 0
    val revoked get() = operations and 32 != 0

    companion object {
        fun build(
            phase: ClipboardSyncUiPhase, current: Boolean, background: Boolean,
            connected: Boolean, notify: Boolean, pending: Boolean, sending: Boolean, diagnostic: Boolean,
        ): SyncSurface {
            val code = when (phase) {
                ClipboardSyncUiPhase.CONNECTING -> 0
                ClipboardSyncUiPhase.SUBSCRIBING -> 1
                ClipboardSyncUiPhase.ACTIVE -> 2
                ClipboardSyncUiPhase.RECONNECTING -> 3
                ClipboardSyncUiPhase.PAUSED -> 4
                ClipboardSyncUiPhase.CLOSING -> 5
                ClipboardSyncUiPhase.CLOSED -> 6
            }
            val result: IntArray? = try {
                RustUi.page(81, intArrayOf(code, current.bit(), background.bit(), connected.bit(),
                    notify.bit(), pending.bit(), sending.bit(), diagnostic.bit()))
            } catch (_: UnsatisfiedLinkError) { null }
            return decode(result, current, background, notify)
        }

        internal fun decode(frame: IntArray?, current: Boolean, background: Boolean, notify: Boolean): SyncSurface {
            if (frame != null && frame.size == 4 && frame[0] == 1 &&
                frame[1] in 0..3 && frame[2] in 0..3 && frame[3] in 0..63
            ) return SyncSurface(frame[1], frame[2], frame[3])
            // On a mismatched native library never issue a new send / enable
            // action. Back navigation and shutting down an active link survive.
            val revoked = background && !notify
            return SyncSurface(0, if (revoked) 3 else background.bit(),
                (if (current && background) 16 else 0) or (if (revoked) 32 else 0))
        }
    }
}

/** A permission result cannot cross a pause, reconnect, route or peer change. */
internal class LinkConsent(state: ClipboardSyncUiState) {
    private val id = state.deviceId
    private val session = state.sessionId
    fun valid(live: ClipboardSyncUiState, visible: Boolean, active: Boolean) =
        visible && !active && live.deviceId == id && live.sessionId == session &&
            live.isRunning && live.phase != ClipboardSyncUiPhase.CLOSING
}
