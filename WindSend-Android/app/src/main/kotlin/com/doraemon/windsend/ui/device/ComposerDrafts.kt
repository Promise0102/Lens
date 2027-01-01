package com.doraemon.windsend.ui.device

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.compose.ui.text.TextRange
import com.doraemon.windsend.ui.rust.RustUi

internal data class DraftSnapshot(val text: String, val selection: TextRange)

/** Retain plain values across window recreation. Only this Activity owns
 * native editors and the saved-state provider. */
internal fun ComponentActivity.windowDrafts(
    detached: MutableMap<String, DraftSnapshot>,
    onMemoryOnly: (deviceId: String, characterCount: Int) -> Unit,
): ComposerDrafts {
    val key = "windsend.composer.drafts"
    savedStateRegistry.consumeRestoredStateForKey(key)?.let { saved ->
        for (id in saved.keySet()) {
            val item = saved.getBundle(id) ?: continue
            val text = item.getString("text") ?: continue
            val start = item.getInt("start").coerceIn(0, text.length)
            val end = item.getInt("end").coerceIn(0, text.length)
            detached.putIfAbsent(id, DraftSnapshot(text, TextRange(start, end)))
        }
    }
    val drafts = ComposerDrafts(detached)
    savedStateRegistry.registerSavedStateProvider(key) {
        Bundle().apply {
            for ((id, draft) in drafts.checkpoint(onMemoryOnly)) putBundle(id, Bundle().apply {
                putString("text", draft.text)
                putInt("start", draft.selection.start)
                putInt("end", draft.selection.end)
            })
        }
    }
    return drafts
}

internal class ComposerDrafts(private val detached: MutableMap<String, DraftSnapshot>) {
    private val active = mutableMapOf<String, ComposerDraft>()

    operator fun get(deviceId: String): ComposerDraft? = active[deviceId]

    fun attach(deviceId: String, editor: ComposerDraft) {
        val prior = active.put(deviceId, editor)
        if (prior === editor) return
        (prior?.snapshot() ?: detached.remove(deviceId))?.let(editor::restore)
    }

    fun detach(deviceId: String, owner: ComposerDraft? = active[deviceId]) {
        if (owner !== active[deviceId]) return
        val editor = active.remove(deviceId) ?: return
        if (editor.content.isNotEmpty()) detached[deviceId] = editor.snapshot()
    }

    private fun ComposerDraft.snapshot() = DraftSnapshot(content.toString(), selection)

    // Android's saved-state transaction is shared by every screen. Prefer the open draft,
    // never truncate a payload, and keep oversized drafts in memory across rotation.
    fun checkpoint(onMemoryOnly: (String, Int) -> Unit): Map<String, DraftSnapshot> = buildMap {
        val ids = active.keys + detached.keys
        if (ids.isEmpty()) return@buildMap
        val lengths = IntArray(ids.size)
        ids.forEachIndexed { index, id ->
            lengths[index] = active[id]?.content?.length ?: detached.getValue(id).text.length
        }
        val plan = RustUi.page(63, lengths)
        ids.forEachIndexed { index, id ->
            when (plan[index]) {
                1 -> put(id, active[id]?.snapshot() ?: detached.getValue(id))
                -1 -> onMemoryOnly(id, lengths[index])
            }
        }
    }

    companion object {
        // Boundary fixture for the wire contract in routes::drafts.
        internal const val SAVED_CHARACTER_BUDGET = 128 * 1024
    }
}
