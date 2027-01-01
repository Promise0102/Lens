package com.doraemon.windsend.ui.backup

import android.graphics.drawable.ColorDrawable
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.AbsListView
import android.widget.BaseAdapter
import android.widget.LinearLayout
import android.widget.ListView
import com.doraemon.windsend.R
import com.doraemon.windsend.backup.ConflictPolicy
import com.doraemon.windsend.backup.RestorePlan
import com.doraemon.windsend.backup.RestoreSelection
import com.doraemon.windsend.ui.device.deviceAddressLabel
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.PanelStyle
import com.doraemon.windsend.ui.rust.PanelView
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.render

/** One immutable archive owns this recycler. Device ordinals remain stable
 * even when the unreadable-store warning or conflict policy appears. */
internal class RestoreWindow(
    private val feed: NativeFeed,
    private val theme: PanelStyle,
    private val review: BackupStep.Review,
    private val scroll: IntArray,
) : LinearLayout(feed.context) {
    private val res = feed.res
    private val backup = review.contents
    private val footer = PanelView(context)
    private var inline = false
    private var restore = true
    private var revision = -1L
    private var currentPlan: RestorePlan? = null
    private var currentSelection: RestoreSelection? = null
    private var visible = false
    private var headers = emptyList<RestoreRow>()
    private var draw: (PanelView, RestoreRow?, Int) -> Unit = { _, _, _ -> }
    private val adapter = object : BaseAdapter() {
        override fun hasStableIds() = true
        override fun getCount() = headers.size + backup.devices.size + if (inline) 1 else 0
        override fun getItem(position: Int) = headers.getOrNull(position)
            ?: RestoreRow.Devices.takeIf { position - headers.size < backup.devices.size }
        override fun getItemId(position: Int) = when (val row = getItem(position)) {
            null -> 0L
            RestoreRow.Devices -> RestoreRow.entries.size + 1L + position - headers.size
            else -> row.ordinal + 1L
        }
        override fun getView(position: Int, reusable: View?, parent: ViewGroup): View {
            val panel = reusable as? PanelView ?: PanelView(context)
            val row = getItem(position)
            panel.owner(if (row == null) revision else getItemId(position))
            draw(panel, row, position - headers.size)
            return panel
        }
    }
    private val list = ListView(context).apply {
        setItemsCanFocus(true)
        divider = ColorDrawable(0)
        dividerHeight = feed.size(11)
        adapter = this@RestoreWindow.adapter
        isSaveEnabled = false
        setOnScrollListener(object : AbsListView.OnScrollListener {
            override fun onScrollStateChanged(view: AbsListView, state: Int) = Unit
            override fun onScroll(view: AbsListView, first: Int, count: Int, total: Int) {
                if (count == 0 || !view.isAttachedToWindow || !visible) return
                scroll[0] = first
                scroll[1] = view.getChildAt(0).top - view.paddingTop
            }
        })
    }

    init {
        orientation = VERTICAL
        layoutDirection = res.configuration.layoutDirection
        val edge = feed.size(1)
        setPadding(edge, edge, edge, feed.size(11))
        addView(list, LayoutParams(MATCH_PARENT, 0, 1f))
        addView(footer, MATCH_PARENT, WRAP_CONTENT)
    }

    override fun onMeasure(w: Int, h: Int) {
        // At accessibility sizes and in short windows the summary and its
        // confirmation move into the list instead of covering the choices.
        val width = (MeasureSpec.getSize(w) - paddingLeft - paddingRight).coerceAtLeast(1)
        footer.measure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY),
            MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED))
        val embedded = footer.measuredHeight * 2 > MeasureSpec.getSize(h) - paddingTop - paddingBottom
        if (embedded != inline) {
            inline = embedded
            footer.visibility = if (inline) GONE else VISIBLE
            adapter.notifyDataSetChanged()
        }
        super.onMeasure(w, h)
    }

    fun bind(
        selection: RestoreSelection, plan: RestorePlan, nodes: IntArray, active: Boolean, date: String,
        prefs: List<Pair<String, Boolean>>, confirm: (RestorePlan) -> Unit,
    ) {
        importantForAccessibility = if (active) IMPORTANT_FOR_ACCESSIBILITY_AUTO else IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        // Cancel a press on the summary if a new selection, store snapshot,
        // or operation replaced the plan between finger-down and finger-up.
        if (plan !== currentPlan || selection !== currentSelection || active != visible) revision--
        currentPlan = plan
        currentSelection = selection
        visible = active
        val owner = revision
        footer.owner(owner)
        headers = nodes.drop(2).map { RestoreRow.entries[it] }.filterNot { it == RestoreRow.Devices }
        val update = selection.conflicts == ConflictPolicy.UPDATE
        val all = nodes[1] != 0
        fun text(id: Int) = res.getString(id)
        fun action(role: String, label: String = "", enabled: Boolean = true, tap: () -> Unit) =
            listOf(UiAction(role, label, active && enabled) {
                if (isAttachedToWindow && owner == revision && active && enabled && review.selection === selection) tap()
            })
        draw = { panel, row, index ->
            when (row) {
                RestoreRow.Origin -> panel.render(theme, "summary", backup.source,
                    res.getString(R.string.backup_origin, date, backup.appVersion),
                    hint = if (review.encrypted) "" else text(R.string.backup_plain_import), error = !review.encrypted)
                RestoreRow.Warning -> panel.render(theme, "summary", text(R.string.backup_replace_unreadable_warning), error = true)
                RestoreRow.Settings -> panel.render(theme, "toggle", text(R.string.backup_settings),
                    text(R.string.backup_settings_hint), open = selection.includeSettings,
                    actions = action("main") { review.selection = selection.copy(includeSettings = !selection.includeSettings) })
                RestoreRow.Preferences -> panel.render(theme, "summary",
                    detail = prefs.filterNot { it.second }.joinToString("\n") { it.first },
                    hint = prefs.filter { it.second }.joinToString("\n") { it.first }, error = true)
                RestoreRow.Select -> panel.render(theme, "summary",
                    res.getString(R.string.backup_selected, selection.ids.size, backup.devices.size),
                    actions = action("select", text(if (all) R.string.backup_none else R.string.backup_all)) {
                        val ids = if (all) emptySet() else backup.devices.mapTo(mutableSetOf()) { it.id }
                        review.selection = selection.copy(ids = ids)
                    })
                RestoreRow.Conflicts -> panel.render(theme, "toggle", text(R.string.backup_overwrite),
                    text(if (update) R.string.backup_overwrite_hint else R.string.backup_skip_hint), open = update,
                    actions = action("main") {
                        review.selection = selection.copy(conflicts = if (update) ConflictPolicy.SKIP else ConflictPolicy.UPDATE)
                    })
                RestoreRow.Devices -> {
                    val device = backup.devices[index]
                    val selected = device.id in selection.ids
                    val match = plan.matches[device.id]
                    val detail = buildList {
                        add(deviceAddressLabel(res, device))
                        if (selected && match != null) add(res.getString(
                            if (update) R.string.backup_update_device else R.string.backup_skip_device, match.name))
                        plan.renamed[device.id]?.let { add(res.getString(R.string.backup_rename, it)) }
                    }
                    panel.render(theme, "check", device.name, detail.joinToString("\n"), open = selected,
                        actions = action("main") {
                            val ids = if (selected) selection.ids - device.id else selection.ids + device.id
                            review.selection = selection.copy(ids = ids)
                        })
                }
                null -> panel.render(theme, "summary",
                    if (backup.devices.isEmpty()) "" else res.getString(R.string.backup_counts, plan.added, plan.updated.size, plan.skipped),
                    skippedHint(nodes[0])?.let(::text).orEmpty(),
                    actions = action("confirm", text(R.string.backup_confirm), plan.canApply) { confirm(plan) })
            }
        }
        draw(footer, null, 0)
        adapter.notifyDataSetChanged()
        if (restore) {
            restore = false
            list.setSelectionFromTop(scroll[0], scroll[1])
        }
    }
}
