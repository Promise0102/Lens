package com.doraemon.windsend.ui.home

import android.animation.ValueAnimator
import android.os.SystemClock
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.ScrollView
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.viewinterop.AndroidView
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.PanelView
import com.doraemon.windsend.ui.rust.render
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalAccessibilityManager
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import com.doraemon.windsend.R
import com.doraemon.windsend.feedback.CopyTarget
import com.doraemon.windsend.ui.feedback.ActionFeedback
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

/** A dismissal can be overtaken by a new copy result. Revoke the old
 * targets immediately, even while the old text is still fading. */
internal class FeedbackNotice(private val feed: NativeFeed, private val title: Boolean = false) : ScrollView(feed.context), Runnable {
    private val panel = PanelView(context)
    private var from = 0f
    private var target = 0f
    private var start = 0L
    private var current: ActionFeedback? = null

    init {
        visibility = GONE
        alpha = 0f
        val x = if (title) 0 else feed.size(1)
        val y = if (title) 0 else feed.size(13)
        setPadding(x, y, x, y)
        addView(panel, LayoutParams(MATCH_PARENT, WRAP_CONTENT))
    }

    fun bind(feedback: ActionFeedback?, actions: FeedbackActions, immediate: Boolean = false) {
        if (feedback != null) {
            if (panel.tag != feedback.id) scrollTo(0, 0)
            current = feedback
            panel.notice(feed, feedback, actions, title, true)
        } else if (target == 1f) {
            current?.let { panel.notice(feed, it, actions, title, false) }
            clearFocus()
        }
        importantForAccessibility = if (feedback == null) IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            else IMPORTANT_FOR_ACCESSIBILITY_AUTO
        val next = if (feedback == null) 0f else 1f
        if (next == target && (!immediate || alpha == target)) return
        removeCallbacks(this)
        from = alpha
        target = next
        start = SystemClock.uptimeMillis()
        visibility = VISIBLE
        if (immediate || !isAttachedToWindow || !ValueAnimator.areAnimatorsEnabled()) from = target
        run()
    }

    override fun run() {
        alpha = RustUi.motion(18, from, (SystemClock.uptimeMillis() - start).toFloat(), target)
        translationY = RustUi.motion(26, alpha, height.toFloat(), 0f)
        if (alpha != target) postOnAnimation(this)
        else if (target == 0f) {
            visibility = GONE
            current = null
            panel.owner(Long.MIN_VALUE)
        }
    }

    override fun dispatchTouchEvent(event: MotionEvent) = target == 0f || super.dispatchTouchEvent(event)
    override fun dispatchKeyEvent(event: KeyEvent) = target != 0f && super.dispatchKeyEvent(event)

    override fun onDetachedFromWindow() {
        removeCallbacks(this)
        from = target
        run()
        super.onDetachedFromWindow()
    }
}

@Composable
internal fun ActionFeedbackBar(
    feedback: ActionFeedback?, actions: FeedbackActions, modifier: Modifier = Modifier, title: Boolean = false,
) {
    val resources = LocalResources.current
    val colors = MaterialTheme.colorScheme
    key(resources, colors, title) {
        AndroidView(
            modifier = if (title) modifier.padding(end = 8.dp) else modifier.centeredMaxContentWidth(),
            factory = { FeedbackNotice(NativeFeed(it, resources, colors), title) },
            update = { it.bind(feedback, actions, immediate = title) },
        )
    }
}

internal fun PanelView.notice(feed: NativeFeed, feedback: ActionFeedback, actions: FeedbackActions,
                              title: Boolean, active: Boolean) {
    owner(feedback.id)
    val res = feed.res
    val open = actions.onOpenDiagnostics
    val controls = mutableListOf<UiAction>()
    for (button in feedback.buttons(open != null)) {
        controls += UiAction(button.glyph, res.getString(button.label), enabled = active) {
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
            failures == 0 -> res.getQuantityString(R.plurals.feedback_review_copies, copies, copies)
            copies == 0 -> res.getQuantityString(R.plurals.feedback_review_failures, failures, failures)
            else -> res.getString(R.string.feedback_review_both,
                res.getQuantityString(R.plurals.feedback_review_failures, failures, failures),
                res.getQuantityString(R.plurals.feedback_review_copies, copies, copies))
        }
        controls += UiAction(if (failures > 0) "warning" else "history", label, active, tap = review.open)
        listOf((if (failures > 0) failures else copies).toString())
    }
    controls += UiAction("close", res.getString(R.string.common_close), active, tap = actions.onDismiss)
    val glyph = when {
        feedback.isError -> "warning"
        feedback.copyTarget != null -> "info"
        else -> "check"
    }
    render(feed.style, if (title) "title_notice" else "notice", feedback.message,
        glyph = glyph, error = feedback.isError, actions = controls, fields = counts)
}
