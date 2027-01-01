package com.doraemon.windsend.ui.settings

import com.doraemon.windsend.ui.rust.SettingsTree
import com.doraemon.windsend.ui.rust.Setting
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustStackScope
import com.doraemon.windsend.ui.rust.CanvasTool
import android.net.Uri
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import com.doraemon.windsend.ui.rust.rustScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import com.doraemon.windsend.ui.rust.RustDivider
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustScaffold
import com.doraemon.windsend.ui.rust.RustText
import com.doraemon.windsend.ui.rust.RustTopBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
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
import com.doraemon.windsend.shortcut.ShortcutSettingsRow
import com.doraemon.windsend.shortcut.TileSettingsRow
import com.doraemon.windsend.ui.feedback.ActionFeedback
import com.doraemon.windsend.ui.history.formatRetentionCount
import com.doraemon.windsend.ui.history.formatRetentionDays
import com.doraemon.windsend.ui.layout.centeredMaxContentWidth
import com.doraemon.windsend.ui.layout.withoutBottom
import com.doraemon.windsend.ui.theme.ThemePreference
import com.doraemon.windsend.ui.theme.scaffoldTopBarColors
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@OptIn(ExperimentalMaterial3Api::class)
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
    val layoutDirection = LocalLayoutDirection.current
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

    @Composable
    fun RenderSetting(setting: Setting) {
        when (setting) {
            Setting.Name -> NavigationSettingRow(
                R.string.settings_local_device_name, "smartphone",
                settings.localDeviceName, onClick = { selectedForm = Setting.Name },
            )
            Setting.Backup -> BackupSettingsRow(onOpenBackup)
            Setting.Shortcuts -> ShortcutSettingsRow(shortcuts, devices)
            Setting.Tiles -> TileSettingsRow()
            Setting.PullSync -> {
                val pullSyncLabel = when {
                    followsFirstDevice -> stringResource(R.string.settings_pull_sync_first)
                    syncDevice != null -> syncDevice.name
                    else -> stringResource(R.string.settings_pull_sync_disabled)
                }
                NavigationSettingRow(
                    R.string.settings_pull_sync_device, "sync",
                    pullSyncLabel, onClick = { selectedForm = Setting.PullSync },
                )
            }
            Setting.FileFolder -> NavigationSettingRow(
                R.string.settings_file_save_dir, "folder",
                fileSaveDisplay ?: stringResource(R.string.settings_file_save_dir_default),
                reset = if (settings.fileSaveTreeUri != null) ({ onFileSaveTreeChanged(null) }) else null,
            ) {
                launchDirectoryPicker(purpose = PURPOSE_SAVE_FILE_DIR) {
                    fileDirPicker.launch(null)
                }
            }
            Setting.ImageFolder -> NavigationSettingRow(
                R.string.settings_image_save_dir, "image",
                imageSaveDisplay ?: stringResource(R.string.settings_image_save_dir_default),
                reset = if (settings.imageSaveTreeUri != null) ({ onImageSaveTreeChanged(null) }) else null,
            ) {
                launchDirectoryPicker(purpose = PURPOSE_SAVE_IMAGE_DIR) {
                    imageDirPicker.launch(null)
                }
            }
            Setting.Picker -> {
                val filePickerSummary = when (val pref = settings.filePickerPreference) {
                    FilePickerPreference.SystemDocument -> {
                        stringResource(R.string.settings_file_picker_system_document)
                    }

                    FilePickerPreference.SystemContent -> {
                        stringResource(R.string.settings_file_picker_system_content)
                    }

                    is FilePickerPreference.CustomApp -> {
                        stringResource(
                            R.string.settings_file_picker_custom_summary,
                            customPickerLabel ?: pref.packageName,
                        )
                    }
                }
                NavigationSettingRow(
                    R.string.settings_file_picker, "file_present",
                    filePickerSummary, onClick = { selectedForm = Setting.Picker },
                )
            }
            Setting.Routing -> NavigationSettingRow(
                R.string.settings_vpn_routing, "security",
                stringResource(settings.vpnRouting.labelRes()), onClick = { selectedForm = Setting.Routing },
            )
            Setting.Notifications -> NavigationSettingRow(
                R.string.settings_transfer_notifications, "devices",
                stringResource(R.string.settings_transfer_notifications_disabled), onClick = onEnableTransferNotifications,
            )
            Setting.Language -> {
                val languageLabel = stringResource(settings.appLanguage.labelRes())
                NavigationSettingRow(
                    R.string.settings_language, "language",
                    languageLabel, onClick = { selectedForm = Setting.Language },
                )
            }
            Setting.SystemTheme -> SwitchSettingRow(
                headlineText = stringResource(R.string.settings_follow_system_theme),
                glyph = "brightness_auto",
                checked = settings.themePreference == ThemePreference.FOLLOW_SYSTEM,
                onCheckedChange = onFollowSystemThemeChanged,
            )
            Setting.DynamicColor -> SwitchSettingRow(
                headlineText = stringResource(R.string.settings_dynamic_color),
                supportingText = stringResource(R.string.settings_dynamic_color_subtitle),
                glyph = "palette",
                checked = settings.useDynamicColor,
                onCheckedChange = onDynamicColorChanged,
            )
            Setting.History -> NavigationSettingRow(
                R.string.settings_history_open, "history",
                stringResource(R.string.settings_history_open_subtitle), onClick = onOpenHistory,
            )
            Setting.RetentionDays -> NavigationSettingRow(
                R.string.settings_history_max_days, "calendar_today",
                formatRetentionDays(resources, settings.historyMaxDays), onClick = { selectedForm = Setting.RetentionDays },
            )
            Setting.RetentionCount -> NavigationSettingRow(
                R.string.settings_history_max_count, "storage",
                formatRetentionCount(resources, settings.historyMaxCount), onClick = { selectedForm = Setting.RetentionCount },
            )
            Setting.LogLevel -> NavigationSettingRow(
                R.string.settings_min_log_level, "tune",
                settings.diagnosticMinLevel.name, onClick = { selectedForm = Setting.LogLevel },
            )
            Setting.Diagnostics -> {
                val startupSummary = startupMetrics.firstFrameMillis?.let {
                    stringResource(R.string.settings_first_frame_ms, it)
                } ?: stringResource(R.string.settings_measuring_first_frame)
                NavigationSettingRow(
                    R.string.settings_diagnostics_entry, "bug_report",
                    pluralStringResource(R.plurals.settings_diagnostics_summary,
                        recordedEventCount.coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
                        recordedEventCount, startupSummary), onClick = onOpenDiagnostics,
                )
            }
        }
    }

    val tree = remember(notificationsEnabled) { SettingsTree(Build.VERSION.SDK_INT, notificationsEnabled) }
    RustScaffold(
        topBar = {
            RustTopBar(
                colors = scaffoldTopBarColors(),
                title = { RustText(stringResource(R.string.settings_title)) },
                navigationIcon = {
                    CanvasTool("back", stringResource(R.string.common_back), onClick = onBack)
                },
            )
        },
    ) { innerPadding ->
        RustBox(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding.withoutBottom(layoutDirection))
                .rustScroll(rememberScrollState()),
            contentAlignment = Alignment.TopCenter,
        ) {
            RustColumn(
                modifier = Modifier
                    .centeredMaxContentWidth()
                    .padding(start = tree.margin, top = tree.margin, end = tree.margin,
                        bottom = tree.margin + innerPadding.calculateBottomPadding()),
                verticalArrangement = Arrangement.spacedBy(tree.margin),
            ) {
                for ((group, rows) in tree.groups) key(group) {
                    SettingsSection(sectionTitles[group], tree.headingGap) {
                        rows.forEachIndexed { index, setting ->
                            if (index > 0) RustDivider()
                            key(setting) { RenderSetting(setting) }
                        }
                    }
                }
            }
        }
    }

    // Only the main route participates in composition. Android owns the
    // modal window and its IME, Rust supplies the complete settings form.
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

@Composable
private fun SettingsSection(
    @StringRes titleRes: Int,
    gap: androidx.compose.ui.unit.Dp,
    content: @Composable RustStackScope.() -> Unit,
) {
    RustColumn(verticalArrangement = Arrangement.spacedBy(gap)) {
        RustText(
            text = stringResource(titleRes),
            style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.primary,
            modifier = Modifier.padding(horizontal = 4.dp).semantics { heading() },
        )
        SettingsSectionCard(content = content)
    }
}

private const val PURPOSE_SAVE_FILE_DIR = "save_file_dir"
private const val PURPOSE_SAVE_IMAGE_DIR = "save_image_dir"
