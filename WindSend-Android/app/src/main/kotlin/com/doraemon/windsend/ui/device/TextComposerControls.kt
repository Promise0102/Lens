package com.doraemon.windsend.ui.device

import android.content.res.Resources
import com.doraemon.windsend.R
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.ui.rust.PanelStyle
import com.doraemon.windsend.ui.rust.PanelView
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.render

/** Shared header and footer snapshot. Only state flags go to Rust; the
 * message and diagnostic identifiers remain in the Android session. */
internal class DraftControls(
    private val res: Resources,
    private val style: PanelStyle,
    private val page: IntArray,
    private val visible: Boolean,
    private val state: TextComposerState,
    private val onPaste: () -> Unit,
    private val onSend: () -> Unit,
) {
    private fun action(role: String, label: Int, enabled: Boolean = true, tap: () -> Unit) =
        UiAction(role, res.getString(label), visible && enabled, tap = tap)

    private val paste = action("content_paste", R.string.text_composer_paste, tap = onPaste)
    private val send = action("send", if (state.failedOpId == null) R.string.common_send else R.string.common_retry,
        page[6] != 0, onSend)

    fun head(panel: PanelView, peer: DeviceProfile, back: () -> Unit, diagnostics: (String) -> Unit) {
        val failed = state.sendState as? ComposerSendState.Failed
        val detail = when (page[5]) {
            1 -> res.getString(R.string.quick_text_destination)
            2 -> "✓ " + res.getString(R.string.text_composer_sent)
            3 -> failed?.message.orEmpty()
            else -> ""
        }
        val actions = buildList {
            add(action("back", R.string.common_back, tap = back))
            for (id in page.drop(7)) when (id) {
                0 -> if (failed != null) add(action("bug_report", R.string.feedback_action_diagnostics) {
                    if (state.sendState === failed) diagnostics(failed.opId)
                })
                1 -> add(action("cleaning_services", R.string.common_clear, tap = state::clear))
                2 -> add(paste)
                3 -> add(send)
            }
        }
        panel.render(style, "draft_head", peer.name, detail, open = page[0] != 0, busy = state.isSending,
            actions = actions, glyph = if (peer.isRelayOnly) "cloud" else "computer",
            connected = page[5] == 2, error = page[5] == 3)
    }

    fun footer(panel: PanelView) {
        val count = state.characterCount
        panel.render(style, "draft_send", res.getQuantityString(R.plurals.text_composer_char_count, count, count),
            open = page[2] != 0, busy = state.isSending, actions = listOf(paste, send))
    }
}
