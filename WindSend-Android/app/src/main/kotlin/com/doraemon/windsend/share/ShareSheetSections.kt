package com.doraemon.windsend.share

import android.content.res.Resources
import com.doraemon.windsend.R
import com.doraemon.windsend.platform.UserErrorMessageMapper

// Resolve user content only inside the Activity. The renderer receives flags
// and resource roles without the shared text, filenames, diagnostics or URIs.
internal fun SharedPayload.subtitle(resources: Resources): String = when (this) {
    SharedPayload.Empty -> ""
    is SharedPayload.Files -> resources.getQuantityString(R.plurals.share_payload_files_label, uris.size, uris.size)
    is SharedPayload.TextOnly -> {
        val preview = text.replace('\n', ' ').trim()
        val end = preview.offsetByCodePoints(0, minOf(48, preview.codePointCount(0, preview.length)))
        if (end < preview.length) preview.substring(0, end) + "…"
        else preview.ifEmpty { resources.getString(R.string.share_payload_text_label) }
    }
}

internal fun ShareFailure.message(resources: Resources, files: Boolean): String = when (this) {
    is ShareFailure.Transfer -> UserErrorMessageMapper.formatTransferFailure(resources, outcome)
    is ShareFailure.Error -> UserErrorMessageMapper.formatThrowable(resources, throwable)
    is ShareFailure.Summary.Known -> UserErrorMessageMapper.formatErrorKind(resources, kind)
    ShareFailure.Summary.Unconfirmed -> resources.getString(
        if (files) R.string.share_files_unconfirmed else R.string.err_text_delivery_unconfirmed,
    )
}
