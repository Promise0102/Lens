package com.doraemon.windsend.ui.home

import android.content.res.Resources
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.PanelRow
import com.doraemon.windsend.ui.rust.Prompt
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.R
import com.doraemon.windsend.clipboard.CopySource
import com.doraemon.windsend.clipboard.clipboardPreview
import com.doraemon.windsend.feedback.CopyOffer
import com.doraemon.windsend.platform.RemoteClip

internal fun Resources.feedbackReviewPrompt(
    review: FeedbackReview,
    availableCopies: List<CopyOffer>,
    onOpenDiagnostics: ((String) -> Unit)?,
    onCopy: (CopyOffer) -> Unit,
    onClearCopies: () -> Unit,
    onOpenHistory: (String) -> Unit,
    onDismiss: () -> Unit,
): Prompt {
    val copies = review.copies.filterNot { it.isRevoked }
    val sheet = RustUi.page(29, intArrayOf(review.failures.size, copies.size))
    val mixed = sheet[0] == 0
    val title = when (sheet[0]) {
        0 -> R.string.feedback_earlier_results
        1 -> R.string.feedback_earlier_failures
        else -> R.string.feedback_earlier_copies
    }
    val rows = buildList {
        if (mixed) add(PanelRow("prompt", getString(R.string.feedback_earlier_failures)))
        for (failure in review.failures) {
            val details = HomeFeedbackMapper.failureDetails(this@feedbackReviewPrompt, failure)
            val opId = failure.diagnosticOpId
            val controls = if (opId == null || onOpenDiagnostics == null) emptyList()
                else listOf(UiAction("bug_report", getString(R.string.feedback_action_diagnostics)) {
                    onDismiss()
                    onOpenDiagnostics(opId)
                })
            add(PanelRow("result_failure", details.title, details.reason, actions = controls, owner = failure))
        }
        if (mixed) add(PanelRow("prompt", getString(R.string.feedback_earlier_copies)))
        for (item in copies) {
            val target = item.target
            val preview = when (val source = target.source) {
                is CopySource.HistoryText -> source.preview
                is CopySource.SavedFile -> source.item.displayName
                is CopySource.ReceivedClip -> when (val clip = source.clip) {
                    is RemoteClip.Text -> clip.value.clipboardPreview()
                    is RemoteClip.File -> clip.displayName
                }
            }
            add(PanelRow("result_copy", item.peer, preview.ifBlank { getString(R.string.history_type_text) },
                actions = listOf(
                    UiAction("history", getString(R.string.home_menu_history)) {
                        onDismiss()
                        onOpenHistory(target.opId)
                    },
                    UiAction("content_copy", getString(R.string.history_action_copy), item in availableCopies) {
                        if (!item.isRevoked) {
                            onDismiss()
                            onCopy(item)
                        }
                    },
                ), owner = item))
        }
    }
    return Prompt(onDismiss, getString(title), rows = rows, owner = review, actions = buildList {
        if (sheet[1] != 0) add(UiAction("plain", getString(R.string.common_clear)) {
            onClearCopies()
            if (sheet[2] != 0) onDismiss()
        })
        add(UiAction("filled", getString(R.string.common_close), tap = onDismiss))
    })
}
