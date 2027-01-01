package com.doraemon.windsend.ui.feedback

import androidx.annotation.StringRes
import com.doraemon.windsend.R

internal enum class FeedbackButtonKind(@StringRes val label: Int, val glyph: String) {
    COPY(R.string.history_action_copy, "content_copy"),
    OPEN(R.string.feedback_action_open, "open_in_new"),
    SHARE(R.string.feedback_action_share, "share"),
    DIAGNOSTICS(R.string.feedback_action_diagnostics, "bug_report"),
}
