package com.doraemon.windsend.platform

import android.content.ClipData
import android.content.ClipDescription
import android.os.PersistableBundle
import com.doraemon.windsend.protocol.sync.ClipboardRevision

private const val EXTRA_WINDSEND_WRITE = "com.doraemon.windsend.extra.CLIPBOARD_WRITE"

// Mark the transaction itself. A read after setPrimaryClip could accidentally claim
// another app's intervening copy. Keep any platform metadata such as sensitive flags.
internal fun ClipData.markAppWrite() {
    description.extras = (description.extras ?: PersistableBundle()).apply {
        putBoolean(EXTRA_WINDSEND_WRITE, true)
    }
}

internal fun ClipDescription.revision(): ClipboardRevision? {
    if (extras?.getBoolean(EXTRA_WINDSEND_WRITE) == true) return ClipboardRevision.AppWrite
    return timestamp.takeIf { it > 0L }?.let(ClipboardRevision::External)
}
