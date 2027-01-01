package com.doraemon.windsend.ui.diagnostics

import android.graphics.drawable.ColorDrawable
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.inputmethod.EditorInfo
import android.widget.BaseAdapter
import android.widget.HorizontalScrollView
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.PopupWindow
import android.widget.ScrollView
import androidx.core.view.ViewCompat
import androidx.core.widget.doAfterTextChanged
import com.doraemon.windsend.R
import com.doraemon.windsend.diagnostics.DiagnosticEvent
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticStage
import com.doraemon.windsend.diagnostics.DiagnosticStats
import com.doraemon.windsend.diagnostics.PersistedEventHistory
import com.doraemon.windsend.runtime.StartupMetrics
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.PanelStyle
import com.doraemon.windsend.ui.rust.PanelView
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.TaggedEditor
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.render

internal class LogPlan(input: IntArray) {
    val plan = RustUi.page(71, input)
    val menu = plan.copyOfRange(8, 8 + plan[6])
    val levels = 8 + plan[6]
    val stages = levels + 2 + 2 * plan[levels + 1]
}

// The display signature can be the same for different details or for the
// current and persisted copies of a record. Revoke old callbacks in both cases.
internal class LogOwners {
    private class Owner(val id: Long, val event: DiagnosticEvent) { var expanded = false }
    private var entries = emptyMap<String, Owner>()
    private var next = 1L
    private var disk = false
    fun update(rows: List<DiagnosticEventRow>, source: Boolean) {
        val old = if (source == disk) entries else emptyMap()
        entries = rows.associate { row ->
            row.key to (old[row.key]?.takeIf { it.event == row.event } ?: Owner(next++, row.event))
        }
        disk = source
    }
    fun id(key: String) = entries.getValue(key).id
    fun active(key: String, id: Long) = entries[key]?.id == id
    fun expanded(key: String) = entries[key]?.expanded == true
    fun toggle(key: String, id: Long): Boolean {
        val entry = entries[key]?.takeIf { it.id == id } ?: return false
        entry.expanded = !entry.expanded
        return true
    }
}

/** The editor stays attached while the recycler measures new data. All
 * filters and stats are one scrollable header, so landscape, an IME or
 * large type cannot push the events off the bottom of the window. */
internal class DiagnosticWindow(
    private val feed: NativeFeed,
    private val theme: PanelStyle,
    private val cursor: IntArray,
) : LinearLayout(feed.context) {
    private val res = feed.res
    private val toolbar = PanelView(context)
    private val options = PanelView(context)
    private val popup = PopupWindow(ScrollView(context).apply {
        addView(options, MATCH_PARENT, WRAP_CONTENT)
        setBackgroundColor(0)
    }, WRAP_CONTENT, WRAP_CONTENT, true).apply {
        isOutsideTouchable = true
        setBackgroundDrawable(ColorDrawable(0))
        elevation = feed.size(11).toFloat()
    }
    private val summary = PanelView(context)
    private val source = PanelView(context)
    private val busy = feed.Spinner()
    private val levels = PanelView(context)
    private val stages = PanelView(context)
    private val matches = PanelView(context)
    private val empty = PanelView(context)
    private val clear = feed.Art()
    private val events = ListView(context)
    private var changing = false
    private var queryChanged: ((String) -> Unit)? = null
    private val editor = object : TaggedEditor(context) {
        override fun onSelectionChanged(start: Int, end: Int) {
            super.onSelectionChanged(start, end)
            if (!changing && queryChanged != null && start >= 0 && end >= 0) {
                cursor[0] = start
                cursor[1] = end
            }
        }
    }

    private var rows = emptyList<DiagnosticEventRow>()
    private val owners = LogOwners()
    private var restore = true
    private var disk = false
    private var devices = emptyMap<String,String>()
    private var search = ""
    private lateinit var filter: (String) -> Unit
    private lateinit var copy: (DiagnosticEvent) -> Unit

    private val adapter = object : BaseAdapter() {
        override fun hasStableIds() = true
        override fun getCount() = rows.size
        override fun getItem(position: Int) = rows[position]
        override fun getItemId(position: Int) = owners.id(rows[position].key)
        override fun getView(position: Int, reusable: View?, parent: ViewGroup): View {
            val panel = reusable as? PanelView ?: PanelView(context)
            val id = getItemId(position)
            panel.owner(id)
            eventPanel(panel, id, rows[position])
            return panel
        }
    }

    init {
        orientation = VERTICAL
        layoutDirection = res.configuration.layoutDirection
        isFocusableInTouchMode = true
        ViewCompat.setAccessibilityPaneTitle(options, res.getString(R.string.home_more_options))
        addView(toolbar, MATCH_PARENT, WRAP_CONTENT)
        editor.apply {
            isSingleLine = true
            background = null
            isSaveEnabled = false
            importantForAutofill = IMPORTANT_FOR_AUTOFILL_NO
            imeOptions = EditorInfo.IME_ACTION_SEARCH or EditorInfo.IME_FLAG_NO_EXTRACT_UI
            hint = res.getString(R.string.diagnostics_search_placeholder)
            setHintTextColor(feed.muted)
            setTextColor(feed.ink)
            textLocales = res.configuration.locales
            doAfterTextChanged { if (!changing) queryChanged?.invoke(it.toString()) }
        }
        clear.bind("close", feed.ink)
        clear.action(R.string.diagnostics_search_clear) { editor.text.clear() }
        val bar = feed.Surface(feed.notice, 2).apply {
            orientation = HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            addView(feed.Art().apply { bind("search", feed.muted) }, feed.size(3), feed.size(3))
            addView(editor, LayoutParams(0, WRAP_CONTENT, 1f))
            addView(clear, feed.size(3), feed.size(3))
        }
        addView(bar, MATCH_PARENT, WRAP_CONTENT)
        val header = LinearLayout(context).apply {
            orientation = VERTICAL
            fun lane(panel: PanelView) = HorizontalScrollView(context).apply {
                isHorizontalScrollBarEnabled = false
                addView(panel, WRAP_CONTENT, WRAP_CONTENT)
            }
            for (child in listOf(summary, source, busy, lane(levels), lane(stages), matches, empty)) {
                addView(child, LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = feed.size(10) })
            }
        }
        events.apply {
            setItemsCanFocus(true)
            divider = ColorDrawable(0)
            addHeaderView(header, null, false)
            adapter = this@DiagnosticWindow.adapter
            clipToPadding = false
        }
        addView(events, LayoutParams(MATCH_PARENT, 0, 1f))
    }

    override fun onDetachedFromWindow() {
        popup.setOnDismissListener(null)
        popup.dismiss()
        if (events.childCount > 0) {
            cursor[2] = events.firstVisiblePosition
            cursor[3] = events.getChildAt(0).top
        }
        super.onDetachedFromWindow()
    }

    fun chrome(actions: List<UiAction>, commands: List<UiAction>, expanded: Boolean, dismiss: () -> Unit) {
        toolbar.render(theme, "toolbar", res.getString(R.string.diagnostics_title), actions = actions)
        if (!expanded) {
            popup.setOnDismissListener(null)
            popup.dismiss()
            return
        }
        options.render(theme, "options", actions = commands)
        if (popup.isShowing || !toolbar.isAttachedToWindow) return
        val span = minOf(toolbar.width, feed.px(320))
        val space = popup.getMaxAvailableHeight(toolbar)
        if (space <= 0 || span <= 0) return
        val content = popup.contentView
        content.measure(MeasureSpec.makeMeasureSpec(span, MeasureSpec.EXACTLY),
            MeasureSpec.makeMeasureSpec(space, MeasureSpec.AT_MOST))
        popup.width = span
        popup.height = content.measuredHeight
        popup.setOnDismissListener { dismiss() }
        popup.showAsDropDown(toolbar, 0, 0, Gravity.END)
    }

    fun bind(
        layout: LogPlan, stats: DiagnosticStats, startup: StartupMetrics, history: PersistedEventHistory?,
        crashes: Int, live: Boolean, loading: Boolean, records: List<DiagnosticEventRow>, total: Int,
        query: String, names: Map<String,String>, onQuery: (String) -> Unit,
        onLive: () -> Unit, onSource: (DiagnosticLogSource) -> Unit,
        onLevel: (DiagnosticLevel) -> Unit, onStage: (DiagnosticStage?) -> Unit,
        onFilter: (String) -> Unit, onCopy: (DiagnosticEvent) -> Unit, onCopyMatches: () -> Unit,
        onExport: () -> Unit, onReset: () -> Unit,
    ) {
        val p = layout.plan
        val page = layout.menu
        val edge = feed.px(p[0])
        setPadding(edge,0,edge,0)
        editor.minimumHeight = feed.px(p[2])
        editor.textSize = p[3].toFloat()
        if (queryChanged == null || !TextUtils.equals(editor.text, query)) {
            changing = true
            editor.setText(query)
            fun offset(i:Int) = if (queryChanged == null && cursor[i] >= 0) cursor[i].coerceAtMost(query.length) else query.length
            editor.setSelection(offset(0),offset(1))
            cursor[0] = editor.selectionStart
            cursor[1] = editor.selectionEnd
            changing = false
        }
        queryChanged = onQuery
        clear.visibility = if (p[7] != 0) VISIBLE else GONE
        events.setPadding(0,0,0,edge)
        events.dividerHeight = feed.px(p[1])
        val first = startup.firstFrameMillis?.let { "$it ms" } ?: "—"
        val body = buildList {
            startup.homeReadyMillis?.let { add(res.getString(R.string.diagnostics_home_ready, it)) }
            add(res.getString(R.string.diagnostics_stats_counts, stats.totalRecorded, stats.inMemoryCount, stats.droppedCount))
            add(res.getQuantityString(R.plurals.diagnostics_stats_disk, stats.diskFileCount, stats.diskFileCount,
                formatByteCount(stats.diskTotalBytes)))
        }.joinToString("\n")
        val fromDisk = page[2] == 0
        val hint = history?.takeIf { fromDisk }?.let { res.getQuantityString(R.plurals.diagnostics_disk_history_summary,
            it.totalLinesRead, it.events.size, it.totalLinesRead, crashes) }.orEmpty()
        val tail = res.getString(if (live) R.string.diagnostics_live_tail_on else R.string.diagnostics_live_tail_paused)
        summary.render(theme,"log_stats",res.getString(R.string.diagnostics_main_frame_label,first), body,
            hint = hint, error = crashes > 0, open = live, actions = if (fromDisk) emptyList() else listOf(
                UiAction("live",tail,tap=onLive).apply { description = res.getString(R.string.diagnostics_live_tail_toggle_desc) + ", " + tail }))
        source.render(theme,"segments",selection=fromDisk.bit(),actions=listOf(
            UiAction("current",res.getString(R.string.diagnostics_source_current)) { onSource(DiagnosticLogSource.CURRENT_SESSION) },
            UiAction("disk",res.getString(R.string.diagnostics_source_disk)) { onSource(DiagnosticLogSource.DISK_HISTORY) }))
        busy.visibility = if (loading) VISIBLE else GONE
        fun lane(panel: PanelView, start: Int, level: Boolean) {
            panel.minimumWidth = feed.px(p[if (level) 4 else 5])
            val choices = List(p[start+1]) { i ->
                val id = p[start+2+i*2]
                val target = p[start+3+i*2]
                val label = when {
                    level -> DiagnosticLevel.entries[id].name + "+"
                    id < 0 -> res.getString(R.string.diagnostics_all_stages)
                    else -> DiagnosticStage.entries[id].name
                }
                UiAction(i.toString(), label) {
                    if (level) onLevel(DiagnosticLevel.entries[target]) else onStage(DiagnosticStage.entries.getOrNull(target))
                }
            }
            panel.render(theme,"segments",selection=p[start],actions=choices)
        }
        lane(levels, layout.levels, true)
        lane(stages, layout.stages, false)
        matches.visibility = if (page[1] != 0) VISIBLE else GONE
        if (matches.visibility == GONE) matches.render(theme, "log_strip") else matches.render(theme,"log_strip",
            res.getQuantityString(R.plurals.diagnostics_filtered_match_count, records.size,records.size,total),
            actions=if (page[1] == 2) listOf(
                UiAction("copy",res.getString(R.string.diagnostics_copy_filtered),tap=onCopyMatches),
                UiAction("export",res.getString(R.string.diagnostics_export_filtered),tap=onExport))
            else listOf(UiAction("reset",res.getString(R.string.diagnostics_reset_filters),tap=onReset)))
        empty.visibility = if (page[0] != 0) VISIBLE else GONE
        if (empty.visibility == VISIBLE) empty.render(theme,"log_strip",
            res.getString(if (page[0]==2) R.string.diagnostics_filtered_empty_title else R.string.diagnostics_empty_title))
        filter=onFilter
        copy=onCopy
        val changed = disk != fromDisk || search != query || devices != names
        if (changed || rows !== records) {
            owners.update(records, fromDisk)
            disk=fromDisk
            search=query
            devices=names
            rows=records
            adapter.notifyDataSetChanged()
        }
        if (restore && (records.isNotEmpty() || !loading)) {
            restore = false
            if (cursor[2] in 0..records.size) events.setSelectionFromTop(cursor[2], cursor[3])
        }
    }

    private fun eventPanel(panel: PanelView, id: Long, row: DiagnosticEventRow) {
        val event = row.event
        val opened = owners.expanded(row.key)
        val meta = buildList {
            event.opId?.let { add("op=$it") }
            event.sessionId?.let { add("session=$it") }
            event.deviceId?.let { add(formatDeviceLabel(it,devices)) }
            event.durationMs?.let { add("${it}ms") }
            event.errorKind?.let { add("err=${it.name}") }
        }.joinToString(" · ")
        val controls = mutableListOf(UiAction("open") {
            if (owners.toggle(row.key, id)) adapter.notifyDataSetChanged()
        })
        val details = if (!opened) "" else {
            val query = search.trim()
            val plan = RustUi.page(18,intArrayOf((!event.deviceId.isNullOrBlank()).bit(),event.fields.size,
                (!event.sessionId.isNullOrBlank()).bit(),(!event.opId.isNullOrBlank()).bit(),
                query.equals(event.sessionId,ignoreCase=true).bit(),query.equals(event.opId,ignoreCase=true).bit()))
            for (action in plan.drop(1)) controls += when (action) {
                0 -> UiAction("session",res.getString(R.string.diagnostics_filter_session_id)) {
                    if (owners.active(row.key, id)) filter(checkNotNull(event.sessionId)) }
                1 -> UiAction("operation",res.getString(R.string.diagnostics_filter_op_id)) {
                    if (owners.active(row.key, id)) filter(checkNotNull(event.opId)) }
                else -> UiAction("copy",res.getString(R.string.diagnostics_copy_event)) { if (owners.active(row.key, id)) copy(event) }
            }
            if (plan[0]==0) "" else buildList {
                event.deviceId?.takeIf {it.isNotBlank()}?.let { add("deviceId = $it") }
                event.fields.forEach { (k,v) -> add("$k = $v") }
            }.joinToString("\n")
        }
        val heading = "${event.level.name} · ${event.stage.name}   " + formatTimestamp(event.tsEpochMs,disk)
        panel.render(theme,"log_event",heading,event.event,meta,details,open=opened,actions=controls,
            fields=listOf(event.level.name))
    }
}
