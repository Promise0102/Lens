package com.doraemon.windsend.ui.home

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.doraemon.windsend.clipboard.ClipboardOutcome
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.diagnostics.DiagnosticStage
import com.doraemon.windsend.feedback.AppCompletion
import com.doraemon.windsend.feedback.ClipboardOrigin
import com.doraemon.windsend.feedback.CopyDeferral
import com.doraemon.windsend.feedback.CopyOffer
import com.doraemon.windsend.feedback.CopyRecovery
import com.doraemon.windsend.feedback.CopyTarget
import com.doraemon.windsend.feedback.RecoveryResult
import com.doraemon.windsend.io.SaveDirectoryConfig
import com.doraemon.windsend.transfer.TransferOutcome
import com.doraemon.windsend.ui.feedback.ActionFeedback
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.isActive

/** Only this window can replace its feedback. Copy availability outlives individual bars. */
internal class FeedbackSession(
    private val diagnostics: DiagnosticRecorder,
    private val recoveries: CopyRecovery,
    dispatcher: CoroutineDispatcher = Dispatchers.Main.immediate,
) {
    private val scope = CoroutineScope(SupervisorJob() + dispatcher)
    private var lastEntryId = 0L
    private var current by mutableStateOf<FeedbackEntry?>(null)
    private var pendingUpdate: Update? = null

    private sealed interface Update {
        class Refresh(val owner: FeedbackEntry) : Update
        class Selection(val batch: FeedbackEntry?) : Update
    }

    val feedback: FeedbackEntry?
        get() = current?.takeIf { it.message !== FeedbackMessage.ReviewOnly || review != null }
    val interruptedCopies get() = if (scope.isActive) recoveries.items else emptyList()
    val review: FeedbackReview?
        get() {
            val entry = current ?: return null
            val copies = if (entry.interruptedIds.isEmpty()) emptyList() else {
                interruptedCopies.takeIf { items -> items.any { it.target.opId in entry.interruptedIds } }.orEmpty()
            }
            return FeedbackReview.of(entry.earlier?.failures.orEmpty(), copies)
        }

    fun postFeedback(value: ActionFeedback) = post(FeedbackMessage.Ready(value))

    fun showCompletions(batch: List<AppCompletion>, directories: SaveDirectoryConfig) {
        present(batch.map { it.toMessage(directories) })
    }

    private fun AppCompletion.toMessage(directories: SaveDirectoryConfig): FeedbackMessage = when (this) {
        is AppCompletion.Files -> when (val outcome = event.outcome) {
            is TransferOutcome.Failed -> FailedCompletion.Files(outcome)
            is TransferOutcome.Cancelled -> FeedbackMessage.Cancelled(outcome)
            is TransferOutcome.Success -> FeedbackMessage.Transfer(outcome, opId, directories)
        }
        is AppCompletion.Clipboard -> when (val outcome = result) {
            ClipboardOutcome.EmptyLocal -> FeedbackMessage.EmptyClipboard
            ClipboardOutcome.Pushed -> FeedbackMessage.Pushed(peer)
            is ClipboardOutcome.Reply -> FeedbackMessage.Clipboard(
                outcome.receipt, opId, ClipboardOrigin.Shortcut(peer),
            )
            is ClipboardOutcome.Error -> FailedCompletion.Clipboard(peer, outcome, opId)
        }
    }

    fun post(message: FeedbackMessage) = present(listOf(message))

    private fun present(batch: List<FeedbackMessage>) {
        val previous = feedback?.message as? FeedbackMessage.Receipt
        val ids = mutableMapOf<String, Int>()
        fun role(message: FeedbackMessage?) = when {
            message == null || message.isWithdrawn -> 0
            message is FailedCompletion -> 2
            message is FeedbackMessage.Receipt -> ids.getOrPut(message.opId) { ids.size + 3 }
            else -> 1
        }
        val plan = RustUi.page(52, IntArray(batch.size + 1) { role(if (it == 0) previous else batch[it - 1]) })
        if (plan.isEmpty()) return
        val message = batch[plan[0]]
        if (message is FeedbackMessage.Receipt) recoveries.onPresented(message.opId)
        pendingUpdate = null
        val entryId = ++lastEntryId
        val interrupted = mutableSetOf<String>()
        val failures = mutableListOf<FailedCompletion>()
        fun interrupt(result: FeedbackMessage.Receipt, reason: CopyDeferral) {
            if (recoveries.defer(result.offer, reason)) interrupted.add(result.opId)
        }
        if (plan[2] != 0) interrupt(checkNotNull(previous), CopyDeferral.REPLACED)
        for (i in 3 until plan.size) {
            val slot = plan[i]
            if (slot < 0) failures.add(batch[-slot - 1] as FailedCompletion)
            else interrupt(batch[slot] as FeedbackMessage.Receipt, CopyDeferral.BATCH)
        }
        val summary = if (plan[1] == 0) null else EarlierResults(plan[1], failures)
        current = FeedbackEntry(entryId, message, summary, interrupted)
        summary?.failures?.forEach { failure ->
            diagnostics.record(
                level = DiagnosticLevel.DEBUG, stage = DiagnosticStage.UI,
                event = "ui.feedback.failure_grouped", opId = failure.diagnosticOpId,
                fields = mapOf(
                    "entry" to entryId.toString(), "direction" to failure.direction.name,
                    "earlier" to summary.count.toString(), "failures" to summary.failures.size.toString(),
                ),
            )
        }
    }

    fun onHistoryCopied(opId: String) {
        recoveries.onHistoryCopied(opId)
        val entry = feedback ?: return
        if ((entry.message as? FeedbackMessage.Receipt)?.copyTarget?.opId == opId) dismiss(entry)
    }

    fun dismiss(entry: FeedbackEntry?) {
        if (entry == null || feedback !== entry) return
        current = null
        // A selection starts a new action. Only a refresh depends on the bar staying visible.
        if (pendingUpdate is Update.Refresh) pendingUpdate = null
    }

    // Letting the feedback bar time out or acting on it (Open/Share) finishes the prompt;
    // the item remains accessible in Transfer History without cluttering the Home menu.
    fun expire(entry: FeedbackEntry?) = dismiss(entry)

    fun onActionLaunched(entry: FeedbackEntry?) = dismiss(entry)

    fun clearInterruptedCopies(offers: Collection<CopyOffer>) = recoveries.clearPending(offers)

    fun copyReceived(target: CopyTarget) {
        val entry = feedback ?: return
        val offer = (entry.message as? FeedbackMessage.Receipt)?.offer ?: return
        // The outgoing animation can still dispatch a tap after a retry of the same operation.
        if (offer.target === target) copy(offer, Update.Refresh(entry))
    }

    fun copyInterrupted(item: CopyOffer) {
        if (item !in interruptedCopies) return
        copy(item, Update.Selection(feedback?.takeIf { item.target.opId in it.interruptedIds }))
    }

    private fun copy(offer: CopyOffer, update: Update) {
        recoveries.start(
            scope = scope, offer = offer, fromReview = update is Update.Selection,
            onStart = { pendingUpdate = update },
        ) { result ->
            val next = offer.message(result)
            val owner = when (update) {
                is Update.Refresh -> update.owner
                is Update.Selection -> update.batch
            }
            val previous = owner?.message
            val earlier = owner?.earlier
            val plan = RustUi.page(53, intArrayOf(
                (pendingUpdate === update).bit(), (update is Update.Selection).bit(),
                (owner != null && feedback === owner).bit(),
                when (previous) { is FailedCompletion -> 2; is FeedbackMessage.Receipt -> 3; else -> 1 },
                earlier?.count ?: 0, earlier?.failures?.size ?: 0,
            ))
            if (plan[0] == 0) {
                val deferred = recoveries.defer((next as? FeedbackMessage.Receipt)?.offer, CopyDeferral.LATE)
                if (!deferred) {
                    diagnostics.record(
                        level = DiagnosticLevel.DEBUG, stage = DiagnosticStage.UI,
                        event = "ui.feedback.copy_result_ignored", opId = offer.target.opId,
                        fields = mapOf("reason" to "feedback_changed"),
                    )
                }
                return@start
            }
            pendingUpdate = null
            when (plan[0]) {
                1 -> current = checkNotNull(owner).copy(id = ++lastEntryId, result = next)
                3 -> post(next)
                4 -> {
                    val interrupted = checkNotNull(owner).interruptedIds.toMutableSet()
                    interrupted.remove(offer.target.opId)
                    if (plan[1] != 0 && previous is FeedbackMessage.Receipt &&
                        recoveries.defer(previous.offer, CopyDeferral.REPLACED)
                    ) interrupted.add(previous.opId)
                    val summary = if (plan[2] != 0) {
                        EarlierResults(plan[3], earlier?.failures.orEmpty() + (previous as FailedCompletion))
                    } else earlier
                    current = FeedbackEntry(++lastEntryId, next, summary, interrupted)
                }
            }
        }
    }

    private fun CopyOffer.message(recovery: RecoveryResult): FeedbackMessage = when (recovery) {
        is RecoveryResult.Failed -> FeedbackMessage.Failed(recovery.failure, target.opId)
        RecoveryResult.PartialText -> FeedbackMessage.PartialText(target.opId, target.source.history)
        RecoveryResult.TextUnavailable -> FeedbackMessage.TextUnavailable
        is RecoveryResult.Download -> FeedbackMessage.SavedCopy(recovery.copy, target.opId, peer)
        is RecoveryResult.Reply -> FeedbackMessage.Clipboard(recovery.receipt, target.opId, recovery.origin)
    }

    fun close() {
        pendingUpdate = null
        current = null
        scope.cancel()
    }
}
