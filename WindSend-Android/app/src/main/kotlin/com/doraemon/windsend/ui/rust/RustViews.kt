package com.doraemon.windsend.ui.rust

import androidx.compose.ui.unit.dp
import com.doraemon.windsend.history.HistoryDateBucket
import com.doraemon.windsend.history.HistoryDateGrouper
import com.doraemon.windsend.history.TransferHistoryEntry
import com.doraemon.windsend.ui.history.HistoryActionPolicy
import java.time.ZoneId

// ui/views.rs emits node IDs and dp. Localized text, item identity and
// callbacks stay with the host. Enum positions below are the wire IDs.
internal enum class Body { Loading, Failed, Empty, Content }
internal enum class HomeCommand(val role: String) {
    Settings("settings"), Sort("sort"), History("history"), Copies("copies"), About("about"),
    Brightness("theme"), Palette("colors"), More("more"), Add("add"), Restore("restore"),
    Retry("retry"), Diagnostics("diagnostics"),
}
internal fun Boolean.bit() = if (this) 1 else 0

internal class HomeTree(
    devices: Int, pending: Int, width: Int, fontScale: Float,
    feedback: Boolean, palette: Boolean, canvas: Boolean, sdk: Int,
    seeds: Int, selected: Int, dynamic: Boolean, peers: List<Int>,
) {
    private val nodes = RustUi.page(55, intArrayOf(devices, pending, width, (fontScale * 1000).toInt(),
        feedback.bit(), palette.bit(), canvas.bit(), sdk, seeds, selected, dynamic.bit()) + peers)
    private var at = 0
    private fun next() = nodes[at++]
    private fun commands() = List(next()) { HomeCommand.entries[next()] }
    val body = Body.entries[next()]
    val drawHeader = next() != 0
    val addSize = next().dp
    val side = next().dp
    val top = next().dp
    val bottom = next().dp
    val gap = next().dp
    val maxWidth = next().dp
    val stateX = next().dp
    val stateY = next().dp
    val popupWidth = next().dp
    val transferGap = next().dp
    val header = commands()
    val menu = commands()
    val colors = List(next() / 2) { next() to (next() != 0) }
    val stateActions = commands()
    val rows = List(next()) { DeviceTree(::next) }

    init { check(at == nodes.size && rows.size == peers.size) }
}

internal enum class Setting {
    Name, Backup, Shortcuts, Tiles, PullSync, FileFolder, ImageFolder, Picker,
    Routing, Notifications, Language, SystemTheme, DynamicColor,
    History, RetentionDays, RetentionCount, LogLevel, Diagnostics,
}

internal class SettingsTree(sdk: Int, notifications: Boolean) {
    private val nodes = RustUi.page(1, intArrayOf(sdk, notifications.bit()))
    val margin = nodes[0].dp
    val headingGap = nodes[1].dp
    val groups = nodes.groups(2) { Setting.entries[it] }
}

internal fun <T> IntArray.groups(start: Int, row: (Int) -> T) = buildList {
    var cursor = start
    while (cursor < this@groups.size) {
        val id = this@groups[cursor++]
        val children = List(this@groups[cursor++]) { row(this@groups[cursor++]) }
        add(id to children)
    }
}

internal enum class DeviceButton { Header, Compose, More, Retry, Connect, Copy, Push, Files }
internal class DeviceTree(next: () -> Int) {
    val clipboard = next() != 0
    val transfer = next() != 0
    val state = next()
    val hint = next()
    val busyDelay = next().toLong()
    val selected = next() != 0
    val connected = next() != 0
    val buttons = List(next()) {
        val command = next()
        DeviceButton.entries[command / 2] to (command and 1 != 0)
    }
}

// Calendar membership is computed once per result snapshot, independently
// of whether the pinned section is currently expanded.
internal class HistoryCalendar(val entries: List<TransferHistoryEntry>) {
    // A record retains its identity when pinned or moved to another section.
    fun key(row: Int) = when (row) {
        HistoryTree.PINNED -> "section_pinned_header"
        HistoryTree.LOADER -> "loading_more"
        HistoryTree.END -> "end_of_list"
        else -> if (row < 0) "date_${dates[row.inv()]}" else "entry_${entries[row].id}"
    }

    val dates: List<HistoryDateBucket>
    val ids: IntArray
    init {
        val now = System.currentTimeMillis()
        val zone = ZoneId.systemDefault()
        val index = linkedMapOf<HistoryDateBucket, Int>()
        ids = IntArray(entries.size) { i ->
            val item = entries[i]
            if (item.isPinned) -1 else {
                val date = HistoryDateGrouper.bucketForTimestamp(item.createdAtEpochMs, now, zone)
                index.getOrPut(date) { index.size }
            }
        }
        dates = index.keys.toList()
    }

    // Resolve just the observed windows. A pinned row keeps its original
    // entry index when it moves between sections. Never plan or read media.
    private val windows = Array((entries.size + 31) / 32) { window ->
        lazy(LazyThreadSafetyMode.NONE) {
            val first = window * 32
            val size = minOf(32, entries.size - first)
            val metadata = IntArray(size * 4)
            for (i in 0 until size) {
                val entry = entries[first + i]
                val files = entry.filesPayload
                metadata[4 * i] = entry.contentType.dbValue
                metadata[4 * i + 1] = files.items.size
                metadata[4 * i + 2] = files.totalFileCount + files.totalDirectoryCount
                metadata[4 * i + 3] = HistoryActionPolicy.flags(entry)
            }
            val layout = RustUi.page(56, metadata)
            var cursor = 0
            Array(size) {
                val length = layout[cursor++]
                val from = cursor
                cursor += length
                EntryTree(layout.copyOfRange(from, cursor))
            }.also { check(cursor == layout.size) }
        }
    }
    fun card(index: Int) = windows[index / 32].value[index % 32]
}

internal class HistoryTree(
    calendar: HistoryCalendar, loading: Boolean, failed: Boolean, expanded: Boolean,
    more: Boolean, fetching: Boolean,
) {
    private val nodes = RustUi.page(2, intArrayOf(loading.bit(), failed.bit(), expanded.bit(),
        more.bit(), fetching.bit()) + calendar.ids)
    val body = Body.entries[nodes[0]]
    val side = nodes[1].dp
    val top = nodes[2].dp
    val bottom = nodes[3].dp
    val gap = nodes[4].dp
    val pinned = nodes[5]
    val count = nodes.size - 6
    operator fun get(index: Int) = nodes[index + 6]

    companion object {
        const val PINNED = Int.MIN_VALUE
        const val LOADER = PINNED + 1
        const val END = PINNED + 2
    }
}

internal enum class EntryAction { Primary, Detail, Folder, Share, Resend, Pin, Divider, Delete }
internal class EntryTree(nodes: IntArray) {
    val artwork = nodes[0].dp
    val glyph = nodes[1].dp
    val titleLines = nodes[2]
    val summary = nodes[3] != 0
    val disclosure = nodes[4] != 0
    val previewLines = nodes[5]
    val filesShown = nodes[6]
    val showAll = nodes[7] != 0
    val menu = nodes.drop(8).map { EntryAction.entries[it] }
}
