package com.doraemon.windsend.ui.home

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.RustPanel
import com.doraemon.windsend.ui.rust.UiAction
import androidx.compose.runtime.key
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustLabelAction
import androidx.compose.foundation.layout.padding
import com.doraemon.windsend.ui.rust.RustDialog
import com.doraemon.windsend.ui.rust.RustDivider
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustText
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.clipboard.CopySource
import com.doraemon.windsend.clipboard.clipboardPreview
import com.doraemon.windsend.feedback.CopyOffer
import com.doraemon.windsend.platform.RemoteClip

@Composable
internal fun FeedbackReviewDialog(
    review: FeedbackReview,
    availableCopies: List<CopyOffer>,
    onOpenDiagnostics: ((String) -> Unit)?,
    onCopy: (CopyOffer) -> Unit,
    onClearCopies: () -> Unit,
    onOpenHistory: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val copies = review.copies.filterNot { it.isRevoked }
    val sheet = RustUi.page(29, intArrayOf(review.failures.size, copies.size))
    val mixed = sheet[0] == 0
    val title = when (sheet[0]) {
        0 -> R.string.feedback_earlier_results
        1 -> R.string.feedback_earlier_failures
        else -> R.string.feedback_earlier_copies
    }
    RustDialog(
        onDismissRequest = onDismiss,
        title = { RustText(stringResource(title)) },
        text = {
            RustColumn {
                if (mixed) SectionTitle(stringResource(R.string.feedback_earlier_failures))
                review.failures.forEachIndexed { index, failure ->
                    if (index != 0) RustDivider()
                    val details = HomeFeedbackMapper.failureDetails(LocalResources.current, failure)
                    val opId = failure.diagnosticOpId
                    val controls = if (opId == null || onOpenDiagnostics == null) emptyList()
                    else listOf(UiAction("bug_report", stringResource(R.string.feedback_action_diagnostics)) {
                        onDismiss()
                        onOpenDiagnostics(opId)
                    })
                    key(failure) { RustPanel("result_failure", details.title, details.reason, actions = controls) }
                }
                if (mixed) SectionTitle(stringResource(R.string.feedback_earlier_copies))
                copies.forEachIndexed { index, item ->
                    if (index != 0) RustDivider()
                    val target = item.target
                    val preview = when (val source = target.source) {
                        is CopySource.HistoryText -> source.preview
                        is CopySource.SavedFile -> source.item.displayName
                        is CopySource.ReceivedClip -> when (val clip = source.clip) {
                            is RemoteClip.Text -> clip.value.clipboardPreview()
                            is RemoteClip.File -> clip.displayName
                        }
                    }
                    key(item) {
                        RustPanel("result_copy", item.peer, preview.ifBlank { stringResource(R.string.history_type_text) },
                            actions = listOf(
                                UiAction("history", stringResource(R.string.home_menu_history)) {
                                    onDismiss()
                                    onOpenHistory(target.opId)
                                },
                                UiAction("content_copy", stringResource(R.string.history_action_copy), item in availableCopies) {
                                    onDismiss()
                                    onCopy(item)
                                },
                            ))
                    }
                }
            }
        },
        dismissButton = if (sheet[1] != 0) {
            {
                RustLabelAction(
                    label = stringResource(R.string.common_clear),
                    onClick = {
                        onClearCopies()
                        if (sheet[2] != 0) onDismiss()
                    },
                )
            }
        } else null,
        confirmButton = { RustLabelAction(stringResource(R.string.common_close), onClick = onDismiss) },
    )
}

@Composable
private fun SectionTitle(title: String) {
    RustText(
        title, modifier = Modifier.padding(vertical = 8.dp),
        style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary,
    )
}
