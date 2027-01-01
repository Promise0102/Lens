package com.doraemon.windsend.ui.settings

import android.content.Intent
import androidx.compose.runtime.saveable.rememberSaveable
import com.doraemon.windsend.shortcut.ShortcutSheet
import com.doraemon.windsend.shortcut.TilePreferencesActivity
import com.doraemon.windsend.ui.rust.SettingsTree
import com.doraemon.windsend.ui.rust.Setting
import android.net.Uri
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.semantics.heading
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.doraemon.windsend.R
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.feedback.hasNotificationPermission
import com.doraemon.windsend.io.DownloadStorageStore
import com.doraemon.windsend.platform.AppLanguage
import com.doraemon.windsend.platform.FilePickerAppDiscovery
import com.doraemon.windsend.platform.FilePickerLaunchCoordinator
import com.doraemon.windsend.platform.FilePickerPreference
import com.doraemon.windsend.platform.GuardedPickerAttemptOutcome
import com.doraemon.windsend.platform.VpnRouting
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.runtime.PullSyncTarget
import com.doraemon.windsend.runtime.StartupMetrics
import com.doraemon.windsend.shortcut.LauncherShortcuts
import com.doraemon.windsend.ui.feedback.ActionFeedback
import com.doraemon.windsend.ui.history.formatRetentionCount
import com.doraemon.windsend.ui.history.formatRetentionDays
import com.doraemon.windsend.ui.theme.ThemePreference
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
internal fun SettingsScreen(
    shortcuts: LauncherShortcuts,
    settings: AppUiSettings,
    devices: List<DeviceProfile>,
    startupMetrics: StartupMetrics,
    recordedEventCount: Long,
    onBack: () -> Unit,
    onOpenBackup: () -> Unit,
    onLocalDeviceNameChanged: (String?) -> Unit,
    onVpnRoutingChanged: (VpnRouting) -> Unit,
    onFileSaveTreeChanged: (Uri?) -> Unit,
    onImageSaveTreeChanged: (Uri?) -> Unit,
    onFilePickerPreferenceChanged: (FilePickerPreference) -> Unit,
    onPullSyncTargetChanged: (PullSyncTarget) -> Unit,
    onEnableTransferNotifications: () -> Unit,
    onLanguageChanged: (AppLanguage) -> Unit,
    onFollowSystemThemeChanged: (Boolean) -> Unit,
    onDynamicColorChanged: (Boolean) -> Unit,
    onHistoryMaxDaysChanged: (Int) -> Unit,
    onHistoryMaxCountChanged: (Int) -> Unit,
    onOpenHistory: () -> Unit,
    onDiagnosticLevelChanged: (DiagnosticLevel) -> Unit,
    onOpenDiagnostics: () -> Unit,
    onPostFeedback: (ActionFeedback) -> Unit,
    nextDiagnosticOpId: () -> String,
    onRecordPickerFailure: (purpose: String, opId: String, err: Throwable) -> Unit,
) {
    val context = LocalContext.current
    val resources = LocalResources.current
    val lifecycleOwner = LocalLifecycleOwner.current
    var selectedForm by remember { mutableStateOf<Setting?>(null) }
    val syncTarget = settings.pullSyncTarget
    val syncDevice = (syncTarget as? PullSyncTarget.Specific)?.resolve(devices)
    val followsFirstDevice = syncTarget == PullSyncTarget.FirstDevice
    var notificationsEnabled by remember {
        mutableStateOf(hasNotificationPermission(context))
    }

    DisposableEffect(lifecycleOwner, context) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                notificationsEnabled = hasNotificationPermission(context)
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    val fileDirPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocumentTree(),
    ) { uri ->
        if (uri != null) {
            onFileSaveTreeChanged(uri)
        }
    }

    val imageDirPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocumentTree(),
    ) { uri ->
        if (uri != null) {
            onImageSaveTreeChanged(uri)
        }
    }

    val fileSaveDisplay = remember(settings.fileSaveTreeUri) {
        DownloadStorageStore.formatSafTreeDisplayName(settings.fileSaveTreeUri)
    }
    val imageSaveDisplay = remember(settings.imageSaveTreeUri) {
        DownloadStorageStore.formatSafTreeDisplayName(settings.imageSaveTreeUri)
    }
    val customPickerPackage = (settings.filePickerPreference as? FilePickerPreference.CustomApp)?.packageName
    val customPickerLabel by produceState<String?>(
        initialValue = null,
        key1 = customPickerPackage,
        key2 = settings.appLanguage,
    ) {
        value = if (customPickerPackage == null) {
            null
        } else {
            withContext(Dispatchers.IO) {
                FilePickerAppDiscovery.resolveAppLabel(context, customPickerPackage)
            }
        }
    }

    fun launchDirectoryPicker(purpose: String, launch: () -> Unit) {
        val outcome = FilePickerLaunchCoordinator.launchGuarded(primary = launch)
        if (outcome is GuardedPickerAttemptOutcome.Failed) {
            val opId = nextDiagnosticOpId()
            onRecordPickerFailure(purpose, opId, outcome.error)
            onPostFeedback(
                ActionFeedback(
                    id = 0L,
                    message = resources.getString(R.string.err_folder_picker_unavailable),
                    isError = true,
                    diagnosticOpId = opId,
                ),
            )
        }
    }

    var editingShortcut by rememberSaveable { mutableStateOf(false) }
    val tree = remember(notificationsEnabled) { SettingsTree(Build.VERSION.SDK_INT, notificationsEnabled) }
    val panel = SettingsRows(resources)
    with(panel) {
        for ((group, rows) in tree.groups) {
            heading(sectionTitles[group])
            for (setting in rows) when (setting) {
                Setting.Name -> navigate(R.string.settings_local_device_name, "smartphone", settings.localDeviceName) {
                    selectedForm = setting
                }
                Setting.Backup -> navigate(R.string.backup_title, "backup",
                    resources.getString(R.string.backup_subtitle), onClick = onOpenBackup)
                Setting.Shortcuts -> navigate(R.string.shortcut_menu, "push_pin_outlined",
                    resources.getString(R.string.shortcut_settings_hint)) { editingShortcut = true }
                Setting.Tiles -> navigate(R.string.tile_menu, "quick_settings", resources.getString(R.string.tile_settings_hint)) {
                    // The locale override may give us a non-Activity context on Android 8–12.
                    context.startActivity(Intent(context, TilePreferencesActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                }
                Setting.PullSync -> navigate(R.string.settings_pull_sync_device, "sync", when {
                    followsFirstDevice -> resources.getString(R.string.settings_pull_sync_first)
                    syncDevice != null -> syncDevice.name
                    else -> resources.getString(R.string.settings_pull_sync_disabled)
                }) { selectedForm = setting }
                Setting.FileFolder -> navigate(R.string.settings_file_save_dir, "folder",
                    fileSaveDisplay ?: resources.getString(R.string.settings_file_save_dir_default),
                    reset = if (settings.fileSaveTreeUri != null) ({ onFileSaveTreeChanged(null) }) else null) {
                    launchDirectoryPicker(PURPOSE_SAVE_FILE_DIR) { fileDirPicker.launch(null) }
                }
                Setting.ImageFolder -> navigate(R.string.settings_image_save_dir, "image",
                    imageSaveDisplay ?: resources.getString(R.string.settings_image_save_dir_default),
                    reset = if (settings.imageSaveTreeUri != null) ({ onImageSaveTreeChanged(null) }) else null) {
                    launchDirectoryPicker(PURPOSE_SAVE_IMAGE_DIR) { imageDirPicker.launch(null) }
                }
                Setting.Picker -> navigate(R.string.settings_file_picker, "file_present", when (val pref = settings.filePickerPreference) {
                    FilePickerPreference.SystemDocument -> resources.getString(R.string.settings_file_picker_system_document)
                    FilePickerPreference.SystemContent -> resources.getString(R.string.settings_file_picker_system_content)
                    is FilePickerPreference.CustomApp -> resources.getString(R.string.settings_file_picker_custom_summary,
                        customPickerLabel ?: pref.packageName)
                }) { selectedForm = setting }
                Setting.Routing -> navigate(R.string.settings_vpn_routing, "security",
                    resources.getString(settings.vpnRouting.labelRes())) { selectedForm = setting }
                Setting.Notifications -> navigate(R.string.settings_transfer_notifications, "devices",
                    resources.getString(R.string.settings_transfer_notifications_disabled), onClick = onEnableTransferNotifications)
                Setting.Language -> navigate(R.string.settings_language, "language",
                    resources.getString(settings.appLanguage.labelRes())) { selectedForm = setting }
                Setting.SystemTheme -> toggle(R.string.settings_follow_system_theme, "brightness_auto",
                    settings.themePreference == ThemePreference.FOLLOW_SYSTEM, change = onFollowSystemThemeChanged)
                Setting.DynamicColor -> toggle(R.string.settings_dynamic_color, "palette", settings.useDynamicColor,
                    resources.getString(R.string.settings_dynamic_color_subtitle), change = onDynamicColorChanged)
                Setting.History -> navigate(R.string.settings_history_open, "history",
                    resources.getString(R.string.settings_history_open_subtitle), onClick = onOpenHistory)
                Setting.RetentionDays -> navigate(R.string.settings_history_max_days, "calendar_today",
                    formatRetentionDays(resources, settings.historyMaxDays)) { selectedForm = setting }
                Setting.RetentionCount -> navigate(R.string.settings_history_max_count, "storage",
                    formatRetentionCount(resources, settings.historyMaxCount)) { selectedForm = setting }
                Setting.LogLevel -> navigate(R.string.settings_min_log_level, "tune", settings.diagnosticMinLevel.name) {
                    selectedForm = setting
                }
                Setting.Diagnostics -> {
                    val startup = startupMetrics.firstFrameMillis?.let { resources.getString(R.string.settings_first_frame_ms, it) }
                        ?: resources.getString(R.string.settings_measuring_first_frame)
                    navigate(R.string.settings_diagnostics_entry, "bug_report",
                        resources.getQuantityString(R.plurals.settings_diagnostics_summary,
                            recordedEventCount.coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
                            recordedEventCount, startup), onClick = onOpenDiagnostics)
                }
            }
        }
    }
    ShowPreferences(R.string.settings_title, onBack, panel, margin = tree.margin, gap = tree.headingGap)
    if (editingShortcut) ShortcutSheet(shortcuts, devices, null) { editingShortcut = false }

    selectedForm?.let { key ->
        val colors = MaterialTheme.colorScheme
        val peers = if (key == Setting.PullSync) devices else emptyList()
        DisposableEffect(context, resources, colors, key, settings, peers) {
            val dialog = SettingsFormWindow(context, resources, key, colors) { selectedForm = null }
            when (key) {
                Setting.Name -> dialog.localDeviceName(settings, onLocalDeviceNameChanged)
                Setting.Picker -> dialog.picker(settings.filePickerPreference, onFilePickerPreferenceChanged)
                Setting.RetentionDays -> dialog.retention(settings.historyMaxDays, onHistoryMaxDaysChanged)
                Setting.RetentionCount -> dialog.retention(settings.historyMaxCount, onHistoryMaxCountChanged)
                Setting.Language -> dialog.choices(R.string.settings_language, AppLanguage.entries, settings.appLanguage,
                    { resources.getString(it.labelRes()) }, onLanguageChanged)
                Setting.Routing -> dialog.choices(R.string.settings_vpn_routing, VpnRouting.entries, settings.vpnRouting,
                    { resources.getString(it.labelRes()) }, onVpnRoutingChanged)
                Setting.LogLevel -> dialog.choices(R.string.settings_min_log_level, DiagnosticLevel.entries,
                    settings.diagnosticMinLevel, { it.name }, onDiagnosticLevelChanged)
                Setting.PullSync -> {
                    val options = buildList<PullSyncTarget> {
                        add(PullSyncTarget.Disabled)
                        add(PullSyncTarget.FirstDevice)
                        peers.forEach { add(PullSyncTarget.Specific(it.id)) }
                    }
                    val selected = if (followsFirstDevice || syncDevice != null) syncTarget else PullSyncTarget.Disabled
                    val names = peers.associate { PullSyncTarget.Specific(it.id) to it.name }
                    dialog.choices(R.string.settings_pull_sync_device, options, selected, { target ->
                        when (target) {
                            PullSyncTarget.Disabled -> resources.getString(R.string.settings_pull_sync_disabled)
                            PullSyncTarget.FirstDevice -> resources.getString(R.string.settings_pull_sync_first)
                            is PullSyncTarget.Specific -> names.getValue(target)
                        }
                    }, onPullSyncTargetChanged)
                }
                else -> error("Unknown modal form $key")
            }
            dialog.show()
            onDispose { dialog.dispose() }
        }
    }
}

internal fun VpnRouting.labelRes(): Int = when (this) {
    VpnRouting.SYSTEM -> R.string.settings_vpn_system
    VpnRouting.LAN_ONLY -> R.string.settings_vpn_lan
    VpnRouting.RELAY_ONLY -> R.string.settings_vpn_relay
    VpnRouting.LAN_AND_RELAY -> R.string.settings_vpn_lan_and_relay
}

internal fun AppLanguage.labelRes(): Int = when (this) {
    AppLanguage.FOLLOW_SYSTEM -> R.string.settings_language_system
    AppLanguage.ENGLISH -> R.string.settings_language_english
    AppLanguage.CHINESE -> R.string.settings_language_chinese
}

private val sectionTitles = intArrayOf(
    R.string.settings_section_device_backup,
    R.string.settings_section_quick_actions,
    R.string.settings_section_files_storage,
    R.string.settings_section_network_transfers,
    R.string.settings_section_appearance,
    R.string.settings_section_history,
    R.string.settings_section_diagnostics,
)

private const val PURPOSE_SAVE_FILE_DIR = "save_file_dir"
private const val PURPOSE_SAVE_IMAGE_DIR = "save_image_dir"
