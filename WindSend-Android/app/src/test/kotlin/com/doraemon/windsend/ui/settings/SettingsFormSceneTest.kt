package com.doraemon.windsend.ui.settings

import com.doraemon.windsend.history.HistoryRetentionPolicy
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.Setting
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SettingsFormSceneTest {
    private fun scene(setting: Setting, vararg input: Int): IntArray =
        RustUi.page(60, intArrayOf(setting.ordinal) + input)

    private fun IntArray.rows(): List<List<Int>> {
        assertTrue(size >= 12 && size % 6 == 0)
        val rows = drop(6).chunked(6)
        assertEquals(rows.size, rows.map { it[0] to it[1] }.toSet().size)
        assertEquals(FormRole.Title.ordinal, rows.first()[0])
        rows.forEach {
            val role = FormRole.entries[it[0]]
            if (role in setOf(FormRole.App, FormRole.Option, FormRole.Cancel, FormRole.Save,
                    FormRole.Reset, FormRole.Field, FormRole.Close)) assertTrue(it[4] >= 48)
        }
        return rows
    }

    @Test
    fun settingsOrdinalsMapToTheirOwnRadioGroupsAndOneCurrentRecipient() {
        for (setting in listOf(Setting.PullSync, Setting.Language, Setting.LogLevel, Setting.Routing)) {
            for (selected in 0..5) {
                val rows = scene(setting, 6, selected).rows()
                val checked = rows.filter { it[0] == FormRole.Option.ordinal && it[2] == 1 }
                assertEquals(selected, checked.single()[1])
                assertEquals(setting == Setting.Routing, rows.any { it[0] == FormRole.Hint.ordinal })
                assertEquals(FormRole.Close.ordinal, rows.last()[0])
            }
        }
    }

    @Test
    fun numericEditorAndCustomRadioSurviveRoundTrip() {
        for ((setting, presets) in listOf(Setting.RetentionCount to HistoryRetentionPolicy.PRESET_COUNTS,
                Setting.RetentionDays to HistoryRetentionPolicy.PRESET_DAYS)) {
            val view = scene(setting, 0, 1_234_567, *presets.toIntArray())
            val rows = view.rows().filter { it[0] == FormRole.Option.ordinal }
            assertEquals(presets + listOf(-1), rows.map { it[1] })
            assertEquals(-1, rows.single { it[2] and 1 != 0 }[1])
            val edit = scene(setting, 1, 1, 2, 3, 4, 5, 6, 7)
            assertEquals(1_234_567, edit[4])
            assertEquals(1, edit[5])
            assertEquals(1, edit.rows().last()[2])
            assertEquals(0, scene(setting, 1).rows().last()[2])
            assertEquals(0, scene(setting, 1, 0)[4])
            assertEquals(-1, scene(setting, 1, 10)[4])
        }
    }

    @Test
    fun stalePackageProbeDoesNotWarnForADetectedAppOrSystemPicker() {
        val manual = scene(Setting.Picker, 2, 1, 1, -1, 0, 2, 1)
        assertEquals(1, manual[3])
        assertTrue(manual.rows().any { it[0] == FormRole.Unavailable.ordinal })
        val selected = scene(Setting.Picker, 2, 1, 1, 1, 0, 2, 1)
        assertEquals(0, selected[3])
        assertFalse(selected.rows().any { it[0] == FormRole.Unavailable.ordinal })
        assertEquals(1, selected.rows().single { it[0] == FormRole.App.ordinal && it[2] == 1 }[1])
        for (mode in 0..1) {
            val rows = scene(Setting.Picker, mode, 0, 1, -1, 1, 2, 1).rows()
            assertFalse(rows.any { it[0] == FormRole.Field.ordinal || it[0] == FormRole.Unavailable.ordinal })
            assertEquals(1, rows.last()[2])
        }
    }

    @Test
    fun deviceNameAlwaysHasASingleEditorAndResetRequiresPersistedName() {
        for (custom in 0..1) for (valid in 0..1) {
            val rows = scene(Setting.Name, custom, valid).rows()
            assertEquals(1, rows.count { it[0] == FormRole.Field.ordinal })
            assertEquals(custom, rows.count { it[0] == FormRole.Reset.ordinal })
            assertEquals(valid, rows.single { it[0] == FormRole.Save.ordinal }[2])
        }
    }
}
