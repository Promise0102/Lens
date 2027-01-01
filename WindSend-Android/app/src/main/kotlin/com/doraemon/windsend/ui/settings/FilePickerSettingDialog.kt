package com.doraemon.windsend.ui.settings

import com.doraemon.windsend.R
import com.doraemon.windsend.platform.FilePickerAppDiscovery
import com.doraemon.windsend.platform.FilePickerPreference
import com.doraemon.windsend.platform.InstalledFilePickerApp
import com.doraemon.windsend.ui.rust.bit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private enum class FilePickerChoice(val title: Int, val subtitle: Int) {
    SYSTEM_DOCUMENT(R.string.settings_file_picker_system_document, R.string.settings_file_picker_system_document_subtitle),
    SYSTEM_CONTENT(R.string.settings_file_picker_system_content, R.string.settings_file_picker_system_content_subtitle),
    CUSTOM_APP(R.string.settings_file_picker_custom_app, R.string.settings_file_picker_custom_app_subtitle),
}

internal fun SettingsFormWindow.picker(current: FilePickerPreference, confirm: (FilePickerPreference) -> Unit) {
    var choice = when (current) {
        FilePickerPreference.SystemDocument -> FilePickerChoice.SYSTEM_DOCUMENT
        FilePickerPreference.SystemContent -> FilePickerChoice.SYSTEM_CONTENT
        is FilePickerPreference.CustomApp -> FilePickerChoice.CUSTOM_APP
    }
    var draft = (current as? FilePickerPreference.CustomApp)?.packageName.orEmpty()
    var apps = emptyList<InstalledFilePickerApp>()
    var scanning = true
    var checking: String? = null
    var probe: Job? = null
    var unavailable: String? = null

    fun present() {
        val name = draft.trim()
        val scene = tree(choice.ordinal, FilePickerPreference.isValidPackageName(name).bit(), name.isNotEmpty().bit(),
            apps.indexOfFirst { it.packageName == name }, scanning.bit(), apps.size, (unavailable == name).bit())
        val target = name.takeIf { scene[3] != 0 }
        if (target != checking) {
            probe?.cancel()
            checking = target
            unavailable = null
            if (target != null) probe = scope.launch {
                val available = withContext(Dispatchers.IO) {
                    FilePickerAppDiscovery.isCustomPickerAvailable(context, target)
                }
                // Ignore completion after the user changes or abandons the app.
                if (checking == target && !available) {
                    unavailable = target
                    present()
                }
            }
        }
        render(scene, R.string.settings_file_picker, draft, { draft = it; present() }) { role, index, _ ->
            when (role) {
                FormRole.Option -> {
                    val option = FilePickerChoice.entries[index]
                    FormItem(res.getString(option.title) + "\n" + res.getString(option.subtitle)) {
                        choice = option
                        present()
                    }
                }
                FormRole.Detected -> FormItem(res.getString(R.string.settings_file_picker_detected_apps))
                FormRole.Scanning -> FormItem(res.getString(R.string.settings_file_picker_scanning_apps))
                FormRole.Empty -> FormItem(res.getString(R.string.settings_file_picker_no_detected_apps))
                FormRole.App -> {
                    val app = apps[index]
                    FormItem(app.label + "\n" + app.packageName) { draft = app.packageName; present() }
                }
                FormRole.Label -> FormItem(res.getString(R.string.settings_file_picker_package_label))
                FormRole.Invalid -> FormItem(res.getString(R.string.settings_file_picker_package_invalid))
                FormRole.Unavailable -> FormItem(res.getString(R.string.settings_file_picker_package_not_found_hint))
                FormRole.Save -> FormItem(res.getString(R.string.common_save)) {
                    val result = when (choice) {
                        FilePickerChoice.SYSTEM_DOCUMENT -> FilePickerPreference.SystemDocument
                        FilePickerChoice.SYSTEM_CONTENT -> FilePickerPreference.SystemContent
                        FilePickerChoice.CUSTOM_APP -> FilePickerPreference.customAppOrNull(draft)
                    }
                    if (result != null) finish { confirm(result) }
                }
                else -> error("Unknown picker action $role")
            }
        }
    }

    present()
    scope.launch {
        apps = withContext(Dispatchers.IO) { FilePickerAppDiscovery.queryInstalledApps(context) }
        scanning = false
        present()
    }
}
