package com.doraemon.windsend.ui.history

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.mapSaver
import androidx.compose.runtime.setValue
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.diagnostics.DiagnosticStage
import com.doraemon.windsend.history.HistoryFileItem
import com.doraemon.windsend.history.TransferHistoryEntry
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive

// Pass identity comparisons, never the history body, operation ID or selected device.
private enum class Change { OPEN, DISMISS, CONFIRM, LOOKUP, REFRESH, UPDATED, MERGE, RESTORE }

private fun Change.command(a: Boolean, b: Boolean = false, c: Boolean = false): Int =
    RustUi.page(39, intArrayOf(ordinal, a.bit(), b.bit(), c.bit()))[0]

internal sealed class HistoryMenuAnchor(val traceName: String) {
    data object Toolbar : HistoryMenuAnchor("toolbar_menu")
    data object DeviceFilter : HistoryMenuAnchor("device_filter_menu")
    data class Entry(val entryId: Long) : HistoryMenuAnchor("entry_menu")
}

// A confirmation takes its target from its source so it can't refer to a different row than its sheet.
internal sealed interface HistoryEntrySource {
    val entry: TransferHistoryEntry

    class Row(override val entry: TransferHistoryEntry) : HistoryEntrySource
}

// Each opening owns its callbacks. Even reopening the same record must invalidate old work.
internal sealed class HistoryInteraction(val traceName: String) {
    data object Browsing : HistoryInteraction("browsing")
    class Menu(val anchor: HistoryMenuAnchor) : HistoryInteraction(anchor.traceName)
    sealed class Lookup(traceName: String) : HistoryInteraction(traceName) {
        class Incoming(val opId: String) : Lookup("incoming")
        class Restore(val entryId: Long) : Lookup("restore")
    }

    class Detail(entry: TransferHistoryEntry, val origin: Origin) : HistoryInteraction("detail"), HistoryEntrySource {
        enum class Origin { LIST, LOOKUP }

        override var entry by mutableStateOf(entry)
            private set

        fun refreshFrom(row: TransferHistoryEntry) {
            require(row.id == entry.id)
            // Only pin metadata changes after insertion. An ID lookup can supply the inline
            // body, but the lighter list projection must never evict it from the sheet.
            val update = Change.MERGE.command(
                entry.inlineText != null, row.inlineText != null,
                entry.isPinned != row.isPinned || entry.pinOrder != row.pinOrder,
            )
            when (update) {
                1 -> entry = row
                2 -> entry = entry.copy(isPinned = row.isPinned, pinOrder = row.pinOrder)
            }
        }
    }

    sealed class Overlay(traceName: String, val parent: Detail?) : HistoryInteraction(traceName)

    class Preview(
        val entry: TransferHistoryEntry,
        val file: HistoryFileItem,
        parent: Detail?,
    ) : Overlay("preview", parent)

    sealed class Confirmation(traceName: String, private val source: HistoryEntrySource) :
        Overlay(traceName, source as? Detail) {
        val entry get() = source.entry
    }

    class Delete(source: HistoryEntrySource) : Confirmation("delete", source)
    class Resend(source: HistoryEntrySource) : Confirmation("resend", source)
    class Cleanup : HistoryInteraction("cleanup")
    class Clear : HistoryInteraction("clear")
}

internal class HistoryInteractions(
    private val diagnostics: DiagnosticRecorder,
    initial: HistoryInteraction = HistoryInteraction.Browsing,
) {
    var current by mutableStateOf(initial)
        private set

    val detail: HistoryInteraction.Detail?
        get() = when (val open = current) {
            is HistoryInteraction.Detail -> open
            is HistoryInteraction.Overlay -> open.parent
            else -> null
        }

    fun show(next: HistoryInteraction) {
        val parent = (next as? HistoryInteraction.Overlay)?.parent
        if (Change.OPEN.command(parent != null, parent === current) == 0) return
        if (next is HistoryInteraction.Confirmation) traceConfirmation(next, "opened")
        if (next is HistoryInteraction.Lookup.Incoming) {
            diagnostics.record(
                level = DiagnosticLevel.DEBUG, stage = DiagnosticStage.UI,
                event = "ui.history.incoming_opened", opId = next.opId,
                fields = mapOf("replaced" to current.traceName),
            )
        }
        current = next
    }

    fun openMenu(anchor: HistoryMenuAnchor) = show(HistoryInteraction.Menu(anchor))

    fun menuAt(anchor: HistoryMenuAnchor): HistoryInteraction.Menu? =
        (current as? HistoryInteraction.Menu)?.takeIf { it.anchor == anchor }

    // The popup can still receive clicks during its exit animation, even after a new opening
    // at the same anchor. Only the opening that rendered the item can authorize its action.
    fun selectMenuItem(owner: HistoryInteraction.Menu, action: () -> Unit) {
        if (dismiss(owner)) action()
    }

    fun openFromList(entry: TransferHistoryEntry) =
        show(HistoryInteraction.Detail(entry, HistoryInteraction.Detail.Origin.LIST))

    fun preview(entry: TransferHistoryEntry, file: HistoryFileItem) =
        show(HistoryInteraction.Preview(entry, file, detail))

    // A window can still deliver events after another opening of the very same record.
    fun dismiss(owner: HistoryInteraction): Boolean {
        val parent = (owner as? HistoryInteraction.Overlay)?.parent
        current = when (Change.DISMISS.command(current === owner, parent != null)) {
            1 -> HistoryInteraction.Browsing
            2 -> checkNotNull(parent)
            else -> return false
        }
        if (owner is HistoryInteraction.Confirmation) traceConfirmation(owner, "dismissed")
        return true
    }

    // Committing retires the sheet as well, before any asynchronous delete or send can start.
    fun confirm(owner: HistoryInteraction.Confirmation, action: (TransferHistoryEntry) -> Unit) {
        if (Change.CONFIRM.command(current === owner) == 0) {
            traceConfirmation(owner, "superseded")
            return
        }
        current = HistoryInteraction.Browsing
        traceConfirmation(owner, "confirmed")
        action(owner.entry)
    }

    private fun traceConfirmation(owner: HistoryInteraction.Confirmation, outcome: String) {
        diagnostics.record(
            level = DiagnosticLevel.DEBUG, stage = DiagnosticStage.UI,
            event = "ui.history.confirmation", opId = owner.entry.diagnosticOpId,
            fields = mapOf(
                "entryId" to owner.entry.id.toString(),
                "action" to owner.traceName,
                "source" to (owner.parent?.traceName ?: "list"),
                "outcome" to outcome,
            ),
        )
    }

    suspend fun resolve(
        request: HistoryInteraction.Lookup,
        incoming: suspend (String) -> TransferHistoryEntry?,
        byId: suspend (Long) -> TransferHistoryEntry?,
        onMissing: () -> Unit,
        onFailure: (Exception) -> Unit,
    ) {
        if (current !== request) return
        val result = try {
            when (request) {
                is HistoryInteraction.Lookup.Incoming -> incoming(request.opId)
                is HistoryInteraction.Lookup.Restore -> byId(request.entryId)
            }
        } catch (cancel: CancellationException) {
            throw cancel
        } catch (error: Exception) {
            currentCoroutineContext().ensureActive()
            if (dismiss(request)) {
                traceLookup(request, "failed")
                onFailure(error)
            }
            return
        }
        currentCoroutineContext().ensureActive()
        when (Change.LOOKUP.command(current === request, result != null)) {
            0 -> traceLookup(request, "superseded", result)
            1 -> {
                traceLookup(request, "opened", result)
                show(HistoryInteraction.Detail(checkNotNull(result), HistoryInteraction.Detail.Origin.LOOKUP))
            }
            else -> {
                traceLookup(request, "missing")
                dismiss(request)
                onMissing()
            }
        }
    }

    private fun traceLookup(
        request: HistoryInteraction.Lookup,
        outcome: String,
        result: TransferHistoryEntry? = null,
    ) {
        val id = (request as? HistoryInteraction.Lookup.Restore)?.entryId ?: result?.id
        diagnostics.record(
            level = DiagnosticLevel.DEBUG, stage = DiagnosticStage.UI,
            event = "ui.history.lookup_finished",
            opId = (request as? HistoryInteraction.Lookup.Incoming)?.opId ?: result?.diagnosticOpId,
            fields = buildMap {
                put("source", request.traceName)
                put("outcome", outcome)
                if (id != null) put("entryId", id.toString())
            },
        )
    }

    suspend fun refreshDetail(
        detailAtStart: HistoryInteraction.Detail?,
        entries: List<TransferHistoryEntry>,
        byId: suspend (Long) -> TransferHistoryEntry?,
    ) {
        val open = detail ?: return
        currentCoroutineContext().ensureActive()
        // A list tap during reload uses the previous page. A notification or restoration
        // that opened meanwhile has its own database snapshot, possibly newer than this page.
        if (Change.REFRESH.command(open === detailAtStart, open.origin == HistoryInteraction.Detail.Origin.LOOKUP) == 0) {
            traceRefresh(open, "newer_lookup")
            return
        }

        val id = open.entry.id
        // Unpinning can move a row off the loaded page. Only a fresh ID read proves deletion.
        val updated = try {
            entries.firstOrNull { it.id == id } ?: byId(id)
        } catch (cancel: CancellationException) {
            throw cancel
        } catch (error: Exception) {
            currentCoroutineContext().ensureActive()
            if (detail !== open) {
                traceRefresh(open, "superseded_error")
                return
            }
            throw error
        }
        currentCoroutineContext().ensureActive()
        when (val result = Change.UPDATED.command(detail === open, updated != null, open === detailAtStart)) {
            0 -> traceRefresh(open, "superseded")
            1 -> {
                traceRefresh(open, "deleted")
                current = HistoryInteraction.Browsing
            }
            else -> {
                open.refreshFrom(checkNotNull(updated))
                if (result == 2) traceRefresh(open, "opened_during_reload")
            }
        }
    }

    private fun traceRefresh(open: HistoryInteraction.Detail, outcome: String) {
        diagnostics.record(
            level = DiagnosticLevel.DEBUG, stage = DiagnosticStage.UI,
            event = "ui.history.detail_refresh", opId = open.entry.diagnosticOpId,
            fields = mapOf(
                "entryId" to open.entry.id.toString(),
                "origin" to open.origin.name,
                "outcome" to outcome,
            ),
        )
    }

    companion object {
        // Only a read-only destination survives recreation. Never save a payload or an armed action.
        private const val OP_ID = "incomingOpId"
        private const val ENTRY_ID = "entryId"

        fun saver(diagnostics: DiagnosticRecorder) = mapSaver(
            save = { history: HistoryInteractions ->
                when (val open = history.current) {
                    is HistoryInteraction.Lookup.Incoming -> mapOf(OP_ID to open.opId)
                    is HistoryInteraction.Lookup.Restore -> mapOf(ENTRY_ID to open.entryId)
                    else -> history.detail?.let { mapOf(ENTRY_ID to it.entry.id) }.orEmpty()
                }
            },
            restore = { saved ->
                val target = when (Change.RESTORE.command(OP_ID in saved, ENTRY_ID in saved)) {
                    1 -> HistoryInteraction.Lookup.Incoming(saved.getValue(OP_ID) as String)
                    2 -> HistoryInteraction.Lookup.Restore(saved.getValue(ENTRY_ID) as Long)
                    else -> HistoryInteraction.Browsing
                }
                HistoryInteractions(diagnostics, target)
            },
        )
    }
}
