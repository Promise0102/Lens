package com.doraemon.windsend.ui.home

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.Reveal
import com.doraemon.windsend.ui.rust.RustVisibility
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import com.doraemon.windsend.R
import com.doraemon.windsend.feedback.CopyTarget
import com.doraemon.windsend.ui.feedback.ActionFeedback
import com.doraemon.windsend.ui.rust.RustPanel
import com.doraemon.windsend.ui.rust.UiAction
import androidx.compose.runtime.key
import com.doraemon.windsend.ui.feedback.FeedbackButtonKind
import com.doraemon.windsend.ui.feedback.FeedbackContent
import com.doraemon.windsend.ui.feedback.FeedbackLaunchers
import com.doraemon.windsend.ui.layout.centeredMaxContentWidth
import kotlinx.coroutines.delay

internal class FeedbackReviewAction(val selection: FeedbackReview, val open: () -> Unit)

internal class FeedbackActions(
    val onCopy: (CopyTarget) -> Unit,
    val onOpenHistory: (String) -> Unit,
    val launchers: FeedbackLaunchers,
    val onOpenDiagnostics: ((String) -> Unit)?,
    val onDismiss: () -> Unit,
    val review: FeedbackReviewAction? = null,
)

@Composable
internal fun FeedbackTimeout(feedback: ActionFeedback?, actions: FeedbackActions, onTimeout: () -> Unit) {
    if (feedback == null) return
    val actionable = actions.review != null || feedback.hasVisibleActions(actions.onOpenDiagnostics != null)
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val base = RustUi.page(28, intArrayOf(actionable.bit()))[0].toLong()
    val timeout = LocalAccessibilityManager.current?.calculateRecommendedTimeoutMillis(
        base, containsText = true, containsIcons = true, containsControls = true,
    ) ?: base
    LaunchedEffect(feedback.id, timeout, lifecycle) {
        // Only time spent in a visible window counts toward the opportunity to act.
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            delay(timeout)
            onTimeout()
        }
    }
}

@Composable
internal fun homeFeedbackNeedsTitle(list: DeviceViewport, feedback: ActionFeedback?, review: Boolean): Boolean {
    if (feedback == null) return false
    // Reserve the full message height up front. Waiting for a rendered snackbar's bounds would
    // let it intercept the first tap and then jump to the title one frame later.
    val density = LocalDensity.current
    val line = with(density) { MaterialTheme.typography.bodyMedium.lineHeight.toDp().roundToPx() }
    val count = feedback.actionCount(canOpenDiagnostics = true)
    val width = list.width
    val requiredPx = remember(width, line, count, review, density) {
        RustUi.page(28, intArrayOf(width, line, count, review.bit(), (density.density * 1000).toInt(), 0))[0]
    }
    val needsTitle by remember(list, requiredPx) {
        derivedStateOf {
            val free = list.free
            free < 0 || !hasFeedbackSpace(true, 0, free, 0, requiredPx)
        }
    }
    return needsTitle
}

// Scaffold keeps the navigation bar and FAB below the feedback. Both are already included
// in the device list's end padding, so only the space before that padding is available.
internal fun hasFeedbackSpace(
    lastCardVisible: Boolean,
    lastCardBottom: Int,
    viewportEnd: Int,
    bottomPadding: Int,
    requiredHeight: Int,
): Boolean = RustUi.page(28, intArrayOf(
    lastCardVisible.bit(), lastCardBottom, viewportEnd, bottomPadding, requiredHeight,
))[0] != 0

@Composable
internal fun ActionFeedbackBar(
    feedback: ActionFeedback?, actions: FeedbackActions, modifier: Modifier = Modifier,
) {
    // Paint the outgoing notice to the end of the exit animation. Never
    // dispatch one of its callbacks against a newer clipboard operation.
    var last by remember { mutableStateOf(feedback) }
    if (feedback != null) last = feedback
    RustVisibility(visible = feedback != null, effect = Reveal.Notice, modifier = modifier,
        onHidden = { last = null }) {
        val current = feedback ?: last ?: return@RustVisibility
        Notice(current, actions, false, feedback != null,
            Modifier.centeredMaxContentWidth().padding(horizontal = 16.dp, vertical = 10.dp))
    }
}

@Composable
internal fun FeedbackTitle(feedback: ActionFeedback, actions: FeedbackActions) =
    Notice(feedback, actions, true, true, Modifier.padding(end = 8.dp))

@Composable
private fun Notice(feedback: ActionFeedback, actions: FeedbackActions, title: Boolean, active: Boolean, modifier: Modifier) {
    val open = actions.onOpenDiagnostics
    val controls = mutableListOf<UiAction>()
    for (button in feedback.buttons(open != null)) {
        controls += UiAction(button.glyph, stringResource(button.label), enabled = active) {
            when (button) {
                FeedbackButtonKind.COPY -> actions.onCopy(checkNotNull(feedback.copyTarget))
                FeedbackButtonKind.OPEN -> when (val content = feedback.content) {
                    is FeedbackContent.Files -> actions.launchers.open(content.actions.open)
                    is FeedbackContent.History -> {
                        actions.onOpenHistory(content.opId)
                        actions.onDismiss()
                    }
                    else -> Unit
                }
                FeedbackButtonKind.SHARE -> when (val content = feedback.content) {
                    is FeedbackContent.Files -> content.actions.share?.let(actions.launchers::share)
                    is FeedbackContent.Text -> actions.launchers.shareText(content.text)
                    else -> Unit
                }
                FeedbackButtonKind.DIAGNOSTICS -> {
                    actions.onDismiss()
                    open?.invoke(checkNotNull(feedback.diagnosticOpId))
                }
            }
        }
    }
    val review = actions.review
    val counts = if (review == null) emptyList() else {
        val failures = review.selection.failures.size
        val copies = review.selection.copies.size
        val label = when {
            failures == 0 -> pluralStringResource(R.plurals.feedback_review_copies, copies, copies)
            copies == 0 -> pluralStringResource(R.plurals.feedback_review_failures, failures, failures)
            else -> stringResource(R.string.feedback_review_both,
                pluralStringResource(R.plurals.feedback_review_failures, failures, failures),
                pluralStringResource(R.plurals.feedback_review_copies, copies, copies))
        }
        controls += UiAction(if (failures > 0) "warning" else "history", label, active, tap = review.open)
        listOf((if (failures > 0) failures else copies).toString())
    }
    controls += UiAction("close", stringResource(R.string.common_close), active, tap = actions.onDismiss)
    val glyph = when {
        feedback.isError -> "warning"
        feedback.copyTarget != null -> "info"
        else -> "check"
    }
    key(feedback.id) {
        RustPanel(if (title) "title_notice" else "notice", feedback.message, modifier = modifier,
            glyph = glyph, error = feedback.isError, actions = controls, fields = counts)
    }
}
