package com.doraemon.windsend.ui.settings

import com.doraemon.windsend.R
import com.doraemon.windsend.history.HistoryRetentionPolicy
import com.doraemon.windsend.ui.history.formatRetentionCount
import com.doraemon.windsend.ui.history.formatRetentionDays
import com.doraemon.windsend.ui.rust.Setting

internal fun SettingsFormWindow.retention(current: Int, select: (Int) -> Unit) {
    val days = setting == Setting.RetentionDays
    val presets = if (days) HistoryRetentionPolicy.PRESET_DAYS else HistoryRetentionPolicy.PRESET_COUNTS
    val title = if (days) R.string.settings_history_max_days else R.string.settings_history_max_count
    val hint = if (days) R.string.settings_history_custom_days_hint else R.string.settings_history_custom_count_hint
    val unlimited = if (days) R.string.settings_history_days_forever_hint else R.string.settings_history_count_unlimited_hint
    fun format(value: Int) = if (days) formatRetentionDays(res, value) else formatRetentionCount(res, value)
    fun present(draft: String?) {
        val scene = if (draft == null) tree(0, current, *presets.toIntArray())
            else tree(1, *IntArray(draft.length) { draft[it].digitToIntOrNull() ?: -1 })
        render(scene, title, draft.orEmpty(), ::present, if (scene[5] != 0) ({ present(null) }) else null) { role, value, flags ->
            when (role) {
                FormRole.Option -> {
                    val label = if (value < 0) {
                        val custom = res.getString(R.string.settings_history_custom_value)
                        if (flags and 1 != 0) custom + " (" + format(current) + ")" else custom
                    } else if (flags and 2 != 0) format(value) + "\n" + res.getString(unlimited)
                    else format(value)
                    FormItem(label) {
                        if (value < 0) present(current.toString()) else finish { select(value) }
                    }
                }
                FormRole.Hint -> FormItem(res.getString(hint))
                FormRole.Save -> FormItem(res.getString(R.string.common_save)) {
                    if (scene[4] >= 0) finish { select(scene[4]) }
                }
                else -> error("Unknown retention action $role")
            }
        }
    }
    present(null)
}
