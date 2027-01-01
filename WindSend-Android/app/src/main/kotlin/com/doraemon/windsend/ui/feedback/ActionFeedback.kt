package com.doraemon.windsend.ui.feedback

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import android.content.res.Resources
import com.doraemon.windsend.feedback.CopyTarget
import com.doraemon.windsend.feedback.FileActions
import com.doraemon.windsend.platform.OperationFailure
import com.doraemon.windsend.platform.UserErrorMessageMapper

internal sealed interface FeedbackContent {
    data class History(val opId: String) : FeedbackContent
    data class Text(val text: String) : FeedbackContent
    data class Files(val actions: FileActions) : FeedbackContent
}

internal data class ActionFeedback(
    val id: Long,
    val message: String,
    val isError: Boolean = false,
    val content: FeedbackContent? = null,
    val diagnosticOpId: String? = null,
    val copyTarget: CopyTarget? = null,
) {
    fun hasVisibleActions(canOpenDiagnostics: Boolean): Boolean = actionCount(canOpenDiagnostics) > 0

    // A clipboard error does not invalidate the saved file's Open and Share targets.
    fun buttons(canOpenDiagnostics: Boolean): List<FeedbackButtonKind> {
        val kind = when (content) {
            null -> 0
            is FeedbackContent.History -> 1
            is FeedbackContent.Text -> 2
            is FeedbackContent.Files -> 3
        }
        return RustUi.page(29, intArrayOf(
            (copyTarget != null).bit(), kind, ((content as? FeedbackContent.Files)?.actions?.share != null).bit(),
            (diagnosticOpId != null && canOpenDiagnostics).bit(),
        )).map { FeedbackButtonKind.entries[it] }
    }

    fun actionCount(canOpenDiagnostics: Boolean) = buttons(canOpenDiagnostics).size
}

internal fun OperationFailure.toActionFeedback(resources: Resources, diagnosticOpId: String?) = ActionFeedback(
    id = 0L,
    message = UserErrorMessageMapper.describeFailure(this).resolve(resources),
    isError = true,
    diagnosticOpId = diagnosticOpId,
)
