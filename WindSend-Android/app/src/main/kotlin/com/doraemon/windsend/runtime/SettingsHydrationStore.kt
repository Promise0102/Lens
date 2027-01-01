package com.doraemon.windsend.runtime

import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.history.HistoryRetentionPolicy
import com.doraemon.windsend.io.SaveDirectoryConfig
import com.doraemon.windsend.platform.AppLanguage
import com.doraemon.windsend.platform.FilePickerPreference
import com.doraemon.windsend.platform.VpnRouting
import com.doraemon.windsend.ui.theme.AppColorSeed
import com.doraemon.windsend.ui.theme.ThemePreference
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

data class AppUiSettings(
    val themePreference: ThemePreference = ThemePreference.FOLLOW_SYSTEM,
    val colorSeed: AppColorSeed = AppColorSeed.BASELINE,
    val useDynamicColor: Boolean = false,
    val vpnRouting: VpnRouting = VpnRouting.SYSTEM,
    val diagnosticMinLevel: DiagnosticLevel = DiagnosticLevel.DEBUG,
    val defaultLocalDeviceName: String = DEFAULT_LOCAL_DEVICE_NAME,
    // Null means follow hardware Build.MODEL so cross-device restores never overwrite a new phone's model.
    val customLocalDeviceName: String? = null,
    // Null indicates permissionless public defaults (Download/WindSend & Pictures/WindSend).
    val fileSaveTreeUri: String? = null,
    val imageSaveTreeUri: String? = null,
    val filePickerPreference: FilePickerPreference = FilePickerPreference.SystemDocument,
    // Devices may be ready before preferences. Never guess a clipboard recipient during that gap.
    val pullSyncTarget: PullSyncTarget = PullSyncTarget.Disabled,
    val notificationPermissionPrompted: Boolean = false,
    // Used on API 26-32; on API 33+ platform LocaleManager is the source of truth.
    val appLanguage: AppLanguage = AppLanguage.FOLLOW_SYSTEM,
    // 0 means keep forever / unlimited, preserving pinned entries in all automatic cleanups.
    val historyMaxDays: Int = HistoryRetentionPolicy.DEFAULT_MAX_DAYS,
    val historyMaxCount: Int = HistoryRetentionPolicy.DEFAULT_MAX_COUNT,
) {
    init {
        require(defaultLocalDeviceName.isNotBlank()) { "defaultLocalDeviceName must not be blank" }
        require(
            customLocalDeviceName == null ||
                customLocalDeviceName == normalizeCustomLocalDeviceName(customLocalDeviceName, defaultLocalDeviceName),
        ) { "customLocalDeviceName must be null or a trimmed non-blank name distinct from defaultLocalDeviceName" }
    }

    val localDeviceName: String
        get() = customLocalDeviceName ?: defaultLocalDeviceName

    val saveDirectories = SaveDirectoryConfig(fileTreeUri = fileSaveTreeUri, imageTreeUri = imageSaveTreeUri)

    fun withLocalDeviceName(rawName: String?): AppUiSettings =
        copy(customLocalDeviceName = normalizeCustomLocalDeviceName(rawName, defaultLocalDeviceName))

    companion object {
        const val DEFAULT_LOCAL_DEVICE_NAME: String = "Android"

        fun normalizeCustomLocalDeviceName(rawName: String?, defaultName: String): String? =
            rawName?.trim()?.takeIf { it.isNotEmpty() && it != defaultName }
    }
}

// Stable slots used by Rust when merging disk reads and backup snapshots.
enum class SettingField {
    THEME_PREFERENCE, COLOR_SEED, USE_DYNAMIC_COLOR, VPN_ROUTING, DIAGNOSTIC_MIN_LEVEL,
    LOCAL_DEVICE_NAME, FILE_SAVE_TREE_URI, IMAGE_SAVE_TREE_URI, FILE_PICKER, PULL_SYNC_TARGET,
    NOTIFICATION_PERMISSION_PROMPTED, APP_LANGUAGE, HISTORY_MAX_DAYS, HISTORY_MAX_COUNT;

    val portable get() = portableMask and (1 shl ordinal) != 0

    companion object {
        private val portableMask = RustRuntime.settingsMerge(false, 0, null)
        val portableFields: List<SettingField> = entries.filter { it.portable }
        val nonPortableFields: List<SettingField> = entries.filterNot { it.portable }
    }
}

// Only presence and retention limits cross JNI. Android keeps typed objects,
// file grants, the hardware model and the selected sync device.
internal fun AppUiSettings.merged(
    dirty: Int, restore: Boolean,
    theme: ThemePreference?, seed: AppColorSeed?, dynamic: Boolean?, vpn: VpnRouting?,
    level: DiagnosticLevel?, name: String?, files: String?, images: String?,
    picker: FilePickerPreference?, pull: PullSyncTarget?, prompted: Boolean?,
    language: AppLanguage?, days: Int?, count: Int?,
): AppUiSettings {
    fun Any?.present() = if (this == null) 0 else 1
    fun String?.text() = if (this != null && isBlank()) 2 else present()
    val normalized = name?.trim()
    val fields = intArrayOf(
        theme.present(), seed.present(), dynamic.present(), vpn.present(), level.present(),
        if (normalized == defaultLocalDeviceName) 2 else normalized.text(),
        files.text(), images.text(), picker.present(), pull.present(), prompted.present(),
        language.present(), days.present(), count.present(), days ?: 0, count ?: 0,
    )
    check(RustRuntime.settingsMerge(restore, dirty, fields) >= 0)
    fun <T> bind(slot: SettingField, value: T?, current: T): T =
        if (fields[slot.ordinal] == 0) current else checkNotNull(value)
    return copy(
        themePreference = bind(SettingField.THEME_PREFERENCE, theme, themePreference),
        colorSeed = bind(SettingField.COLOR_SEED, seed, colorSeed),
        useDynamicColor = bind(SettingField.USE_DYNAMIC_COLOR, dynamic, useDynamicColor),
        vpnRouting = bind(SettingField.VPN_ROUTING, vpn, vpnRouting),
        diagnosticMinLevel = bind(SettingField.DIAGNOSTIC_MIN_LEVEL, level, diagnosticMinLevel),
        customLocalDeviceName = when (fields[SettingField.LOCAL_DEVICE_NAME.ordinal]) {
            1 -> normalized
            2 -> null
            else -> customLocalDeviceName
        },
        fileSaveTreeUri = bind(SettingField.FILE_SAVE_TREE_URI, files, fileSaveTreeUri),
        imageSaveTreeUri = bind(SettingField.IMAGE_SAVE_TREE_URI, images, imageSaveTreeUri),
        filePickerPreference = bind(SettingField.FILE_PICKER, picker, filePickerPreference),
        pullSyncTarget = bind(SettingField.PULL_SYNC_TARGET, pull, pullSyncTarget),
        notificationPermissionPrompted = bind(SettingField.NOTIFICATION_PERMISSION_PROMPTED, prompted, notificationPermissionPrompted),
        appLanguage = bind(SettingField.APP_LANGUAGE, language, appLanguage),
        historyMaxDays = bind(SettingField.HISTORY_MAX_DAYS, fields[14], historyMaxDays),
        historyMaxCount = bind(SettingField.HISTORY_MAX_COUNT, fields[15], historyMaxCount),
    )
}

/**
 * Race-free settings state holder ensuring cold-start async disk hydration never clobbers a
 * setting mutated in memory before the background SharedPreferences read finishes.
 */
class SettingsHydrationStore(
    initial: AppUiSettings,
    private val onVpnRoutingChanged: (VpnRouting) -> Unit = {},
) {
    private val lock = Any()
    private var dirtyFields = 0
    private val _settings = MutableStateFlow(initial)
    val settings: StateFlow<AppUiSettings> = _settings.asStateFlow()

    // Serialize policy updates with hydration and user edits. A queued collector could otherwise
    // briefly route new sockets with a permission the user just revoked.
    private fun publish(next: AppUiSettings) {
        if (next.vpnRouting != _settings.value.vpnRouting) onVpnRoutingChanged(next.vpnRouting)
        _settings.value = next
    }

    fun mutate(vararg fields: SettingField, transform: (AppUiSettings) -> AppUiSettings): AppUiSettings {
        synchronized(lock) {
            for (field in fields) dirtyFields = dirtyFields or (1 shl field.ordinal)
            val next = transform(_settings.value)
            publish(next)
            return next
        }
    }

    fun disablePullSyncForDeletedDevice(deviceId: String): Boolean = synchronized(lock) {
        val target = _settings.value.pullSyncTarget
        if (target !is PullSyncTarget.Specific || target.deviceId != deviceId) return false
        mutate(SettingField.PULL_SYNC_TARGET) { it.copy(pullSyncTarget = PullSyncTarget.Disabled) }
        true
    }

    fun applyHydrated(
        themePreference: ThemePreference?,
        colorSeed: AppColorSeed?,
        useDynamicColor: Boolean?,
        diagnosticMinLevel: DiagnosticLevel?,
        customLocalDeviceName: String?,
        vpnRouting: VpnRouting? = null,
        fileSaveTreeUri: String? = null,
        imageSaveTreeUri: String? = null,
        filePickerPreference: FilePickerPreference? = null,
        pullSyncTarget: PullSyncTarget = PullSyncTarget.Disabled,
        notificationPermissionPrompted: Boolean? = null,
        appLanguage: AppLanguage? = null,
        historyMaxDays: Int? = null,
        historyMaxCount: Int? = null,
    ): AppUiSettings {
        synchronized(lock) {
            val merged = _settings.value.merged(
                dirtyFields, false, themePreference, colorSeed, useDynamicColor, vpnRouting,
                diagnosticMinLevel, customLocalDeviceName, fileSaveTreeUri, imageSaveTreeUri,
                filePickerPreference, pullSyncTarget, notificationPermissionPrompted, appLanguage,
                historyMaxDays, historyMaxCount,
            )
            publish(merged)
            return merged
        }
    }
}
