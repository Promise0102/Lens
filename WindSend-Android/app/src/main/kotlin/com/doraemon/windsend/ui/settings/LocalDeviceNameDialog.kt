package com.doraemon.windsend.ui.settings

import com.doraemon.windsend.R
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.ui.rust.bit

internal fun SettingsFormWindow.localDeviceName(settings: AppUiSettings, save: (String?) -> Unit) {
    fun present(draft: String) {
        val scene = tree((settings.customLocalDeviceName != null).bit(), draft.isNotBlank().bit())
        render(scene, R.string.settings_local_device_name, draft, ::present) { role, _, _ ->
            when (role) {
                FormRole.Hint -> FormItem(res.getString(R.string.settings_local_device_name_hint))
                FormRole.Reset -> FormItem(res.getString(R.string.settings_local_device_name_reset, settings.defaultLocalDeviceName)) {
                    finish { save(null) }
                }
                FormRole.Save -> FormItem(res.getString(R.string.common_save)) { finish { save(draft) } }
                else -> error("Unknown device name action $role")
            }
        }
    }
    present(settings.localDeviceName)
}

/** Bind labels and platform callbacks only after Rust selects the rows. */
internal fun <T> SettingsFormWindow.choices(
    title: Int, values: List<T>, selected: T, label: (T) -> String, select: (T) -> Unit,
) {
    val view = tree(values.size, values.indexOf(selected))
    render(view, title) { role, index, _ ->
        when (role) {
            FormRole.Hint -> FormItem(res.getString(R.string.settings_vpn_routing_hint))
            FormRole.Option -> {
                val value = values[index]
                FormItem(label(value)) { finish { select(value) } }
            }
            else -> error("Unknown option action $role")
        }
    }
}
