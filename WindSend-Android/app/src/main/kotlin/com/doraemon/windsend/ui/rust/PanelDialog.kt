package com.doraemon.windsend.ui.rust

import android.view.View
import android.content.res.Resources
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.LinearLayout
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import com.doraemon.windsend.R

internal sealed interface PromptNode
internal data object ProgressNode : PromptNode

internal class PanelRow(
    val kind: String,
    val title: String,
    val detail: String = "",
    val glyph: String? = null,
    val actions: List<UiAction> = emptyList(),
    val open: Boolean = false,
    val relay: Boolean = false,
    val owner: Any? = null,
    val error: Boolean = false,
    val status: String = "",
    val selection: Int = open.bit(),
) : PromptNode

internal class Prompt(
    val dismiss: () -> Unit,
    val title: String = "",
    val message: String = "",
    val actions: List<UiAction> = emptyList(),
    val rows: List<PromptNode> = emptyList(),
    val width: Int = 0,
    val gap: Int = 0,
    val owner: Any? = null,
)

internal fun Resources.confirmationPrompt(
    title: Int, message: String, action: Int, dismiss: () -> Unit,
    destructive: Boolean = false, rows: List<PromptNode> = emptyList(), owner: Any? = null,
    confirm: () -> Unit,
) = Prompt(dismiss, getString(title), message, listOf(
    UiAction("plain", getString(R.string.common_cancel), tap = dismiss),
    UiAction(if (destructive) "delete" else "filled", getString(action), tap = confirm),
), rows, owner = owner)

/** A single production host for destructive prompts, operation results,
 * options, About and permission explanations. Rust owns order, bounds,
 * headings, layout and all pointer hit tests. Android owns window focus. */
internal class PanelDialog(feed: NativeFeed) : DialogSurface(feed) {
    private var prompt: Prompt? = null
    private var revision = 0L
    private var order = intArrayOf()
    private var previousInput = intArrayOf()

    private val views = mutableMapOf<Any, View>()
    private val inputMetrics by lazy(LazyThreadSafetyMode.NONE) {
        RustUi.page(77, intArrayOf(feed.scale))
    }

    fun bind(model: Prompt) {
        val old = prompt
        if (old === model) return
        val config = res.configuration
        val input = intArrayOf(config.screenWidthDp, config.screenHeightDp,
            feed.scale, model.width, model.title.isNotBlank().bit(), model.message.isNotBlank().bit(),
            model.rows.size, model.actions.size, model.gap, model.rows.any { it is Fields }.bit())
        if (!input.contentEquals(previousInput)) {
            order = RustUi.page(76, input)
            previousInput = input
            widthLimit = px(order[0])
            val pad = px(order[1])
            body.setPadding(pad, pad, pad, pad)
        }
        if (old?.owner !== model.owner) {
            views.clear()
            body.removeAllViews()
        }
        if (model.title != old?.title) setTitle(model.title)
        val used = HashSet<Any>()
        val desired = ArrayList<View>(order.size - 3)
        for (position in 3 until order.size) {
            val slot = order[position]
            val node = model.rows.getOrNull(slot)
            val key: Any = when (node) {
                is Fields -> node.entries.map { it.id }
                ProgressNode -> ProgressNode
                else -> slot
            }
            check(used.add(key))
            val view = views.getOrPut(key) {
                when (node) {
                    is Fields -> InputLane(feed, node, inputMetrics)
                    ProgressNode -> feed.Spinner()
                    else -> PanelView(context)
                }
            }
            when (node) {
                is Fields -> (view as InputLane).bind(node)
                ProgressNode -> Unit
                null -> {
                    val panel = view as PanelView
                    if (slot == -1) panel.render(feed.style, "prompt", model.title, model.message)
                    else panel.render(feed.style, "actions", actions = model.actions)
                }
                is PanelRow -> {
                    val panel = view as PanelView
                    val previous = old?.rows?.getOrNull(slot) as? PanelRow
                    if (previous?.owner !== node.owner || previous?.kind != node.kind) panel.owner(++revision)
                    panel.render(feed.style, node.kind, node.title, node.detail, status = node.status,
                        glyph = node.glyph, actions = node.actions, open = node.open, relay = node.relay,
                        selection = node.selection, error = node.error)
                }
            }
            desired.add(view)
        }
        for (removed in views.keys - used) body.removeView(views.remove(removed))
        // Keep the real Editable and its composing spans attached when
        // validation inserts or retracts a neighbouring message.
        for ((position, view) in desired.withIndex()) {
            val margin = if (position == 0) 0 else px(order[2])
            if (body.getChildAt(position) === view) {
                val params = view.layoutParams as LinearLayout.LayoutParams
                if (params.topMargin != margin) { params.topMargin = margin; view.requestLayout() }
            } else {
                if (view.parent === body) body.removeView(view)
                val params = LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT)
                params.topMargin = margin
                body.addView(view, position, params)
            }
        }
        prompt = model
    }

    override fun cancel() {
        if (isShowing) prompt?.dismiss?.invoke()
    }
}

// Temporary attachment point while the route host is migrated. No Compose
// Dialog, child controls or second copy of the prompt state.
@Composable
internal fun ShowPrompt(prompt: Prompt) {
    val context = LocalContext.current
    val resources = LocalResources.current
    val colors = MaterialTheme.colorScheme
    val dialog = remember(context, resources, colors) {
        PanelDialog(NativeFeed(context, resources, colors))
    }
    DisposableEffect(dialog) {
        dialog.bind(prompt)
        dialog.show()
        onDispose { dialog.dismiss() }
    }
    SideEffect { dialog.bind(prompt) }
}
