package com.doraemon.windsend.ui.sync

import androidx.compose.ui.unit.dp
import com.doraemon.windsend.protocol.sync.ClipboardObservationSource
import com.doraemon.windsend.protocol.sync.ClipboardPayload
import com.doraemon.windsend.sync.CatchUpReceipt
import com.doraemon.windsend.sync.ClipboardSyncTimelineItem
import com.doraemon.windsend.sync.ClipboardSyncUiState
import com.doraemon.windsend.sync.RemoteClipboardApplyOutcome
import com.doraemon.windsend.sync.SyncEventOrigin
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit

// Pass only flags, lengths and sequence numbers, never text, thumbnails or session IDs.
internal fun timelineMetadata(items: List<ClipboardSyncTimelineItem>, session: String): IntArray {
    val records = IntArray(items.size * 5)
    items.forEachIndexed { i, row ->
        if (row !is ClipboardSyncTimelineItem.EventItem) return@forEachIndexed
        val local = row.origin as? SyncEventOrigin.Local
        val result = (row.origin as? SyncEventOrigin.Remote)?.outcome
        val text = row.previewPlainText
        records[5 * i] = 1 or (row.isOutgoing.bit() shl 1) or (row.isImage.bit() shl 2) or
            ((row.payload is ClipboardPayload.ImagePng).bit() shl 3) or
            ((result is RemoteClipboardApplyOutcome.Failed).bit() shl 4) or
            ((result == RemoteClipboardApplyOutcome.Skipped).bit() shl 5) or (row.hasHtml.bit() shl 6) or
            ((local?.source == ClipboardObservationSource.FOREGROUND_CATCH_UP).bit() shl 7) or
            ((local?.sessionId == session).bit() shl 8) or ((row.payload != null).bit() shl 9)
        records[5 * i + 1] = text?.length ?: 0
        // Longer text already qualifies for disclosure. Avoid a full clipboard scan.
        records[5 * i + 2] = if (text == null || text.length > 300) 0 else text.count { it == '\n' }
        records[5 * i + 3] = row.eventId.toInt()
        records[5 * i + 4] = (row.eventId ushr 32).toInt()
    }
    return records
}

internal class TimelineScene(state: ClipboardSyncUiState, diagnostic: Boolean, metadata: IntArray) {
    private val nodes = RustUi.page(57, intArrayOf(state.isPausedByUser.bit(), state.pendingOutboundCount,
        state.canReconnectNow.bit(), diagnostic.bit(), state.isRunning.bit(), state.outboundAckUpTo.toInt(),
        (state.outboundAckUpTo ushr 32).toInt()) + metadata)
    private var at = 0
    private fun next() = nodes[at++]
    private fun group() = IntArray(next()) { next() }
    val width = next().dp
    val top = next().dp
    val bottom = next().dp
    val header = group()
    val rows = List(next()) {
        val index = next()
        val length = next()
        Row(index, if (length == 0) null else {
            val receipt = when (next()) {
                1 -> CatchUpReceipt.CONFIRMED
                2 -> CatchUpReceipt.PENDING
                3 -> CatchUpReceipt.UNCONFIRMED
                else -> null
            }
            Bubble(receipt, next(), IntArray(length) { next() }, group())
        })
    }
    init { check(at == nodes.size) }

    fun transcript(viewport: SyncViewport, first: Boolean, arrived: Boolean) =
        RustUi.page(68, intArrayOf(header[0], header[1], rows.size, header[3],
            viewport.distance, first.bit(), viewport.idle.bit(), arrived.bit()))

    class Row(val index: Int, val bubble: Bubble?)
    class Bubble(
        val receipt: CatchUpReceipt?, val expandedLines: Int, val layout: IntArray, val actions: IntArray,
    )
}

/** Only numbers survive a configuration change. Never put session IDs, clipboard
 * text, event keys, image bytes or a pending sheet operation in the saved state. */
internal class SyncViewport(
    var first: Int = 0, var top: Int = 0, var distance: Int = -1, var idle: Boolean = false,
)

internal class ComposerPlan(widthDp: Int, scale: Int) {
    val frame = RustUi.page(70, intArrayOf(widthDp, scale))
    fun commands(running: Boolean, sending: Boolean, draft: Boolean): Int =
        frame[11 + running.bit() + sending.bit() * 2 + draft.bit() * 4]
}

/** Selection positions are UTF-16 offsets just like Android's Editable.
 * A missing position starts at the end, distinct from the very first offset. */
internal fun selectionOffset(value: Int, length: Int) = if (value < 0) length else value.coerceAtMost(length)

/** A late acknowledgement must not erase an edit that happens to have
 * the same text, or clear a draft that belongs to another session. */
internal class DraftRequest(state: ClipboardSyncUiState, private val revision: Long) {
    private val device = state.deviceId
    private val session = state.sessionId
    fun current(state: ClipboardSyncUiState, active: Boolean) =
        active && state.deviceId == device && state.sessionId == session
    fun canClear(state: ClipboardSyncUiState, active: Boolean, edit: Long) =
        current(state, active) && edit == revision
}

/** Even a matching ID must not authorize an old menu after a reconnect,
 * removal or image eviction. Compare against the live controller snapshot. */
internal class SyncTarget(state: ClipboardSyncUiState, val item: ClipboardSyncTimelineItem.EventItem) {
    private val device = state.deviceId
    private val session = state.sessionId
    fun available(current: ClipboardSyncUiState, active: Boolean) = active &&
        device == current.deviceId && session == current.sessionId && current.timeline.any { it === item }
}
