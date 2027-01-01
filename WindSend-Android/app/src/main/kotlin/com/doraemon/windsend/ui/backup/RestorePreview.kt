package com.doraemon.windsend.ui.backup

import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.runtime.key
import androidx.compose.runtime.saveable.rememberSaveable
import com.doraemon.windsend.ui.rust.NativeFeed
import com.doraemon.windsend.ui.rust.PanelStyle
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.RustBox
import android.os.Build
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.navigationBarsPadding
import com.doraemon.windsend.ui.rust.RustRing
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import com.doraemon.windsend.R
import com.doraemon.windsend.backup.BackupContents
import com.doraemon.windsend.backup.RestorePlan
import com.doraemon.windsend.backup.RestoreSelection
import com.doraemon.windsend.backup.plan
import com.doraemon.windsend.data.DeviceStoreState
import com.doraemon.windsend.history.HistoryRetentionPolicy
import com.doraemon.windsend.platform.FilePickerAppDiscovery
import com.doraemon.windsend.platform.FilePickerPreference
import com.doraemon.windsend.platform.InstalledFilePickerApp
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.runtime.PullSyncTarget
import com.doraemon.windsend.ui.history.formatRetentionCount
import com.doraemon.windsend.ui.history.formatRetentionDays
import com.doraemon.windsend.ui.layout.centeredMaxContentWidth
import com.doraemon.windsend.ui.settings.labelRes
import com.doraemon.windsend.ui.theme.ThemePreference
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.text.DateFormat
import java.util.Date

@Composable
internal fun RestorePreview(
    review: BackupStep.Review,
    deviceStoreState: DeviceStoreState,
    settings: AppUiSettings,
    active: Boolean,
    onConfirm: (RestorePlan) -> Unit,
) {
    if (deviceStoreState !is DeviceStoreState.Settled) {
        RustBox(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            RustRing()
        }
        return
    }
    val backup = review.contents
    val selection = review.selection
    val plan = remember(backup, deviceStoreState, selection) { backup.plan(deviceStoreState, selection) }
    val nodes = restoreRows(backup, selection, plan, deviceStoreState is DeviceStoreState.Failed)
    val locale = LocalResources.current.configuration.locales[0]
    val date = remember(backup, locale) {
        DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT, locale).format(Date(backup.createdAtMillis))
    }
    val colors = MaterialTheme.colorScheme
    val resources = LocalResources.current
    val density = LocalDensity.current
    val direction = LocalLayoutDirection.current
    val lines = if (plan.settings != null) settingsSummary(plan, settings) else emptyList()
    val scroll = rememberSaveable(review.opId) { intArrayOf(0, 0) }
    key(review, colors, density, direction, resources.configuration.locales) {
        AndroidView(
            factory = { context ->
                val feed = NativeFeed(context, resources, colors)
                RestoreWindow(feed, PanelStyle(colors.surface.luminance() < .5f, feed.accent,
                    density.fontScale, feed.rtl), review, scroll)
            },
            modifier = Modifier.centeredMaxContentWidth().fillMaxHeight().navigationBarsPadding(),
            update = { it.bind(selection, plan, nodes, active, date, lines, onConfirm) },
        )
    }
}

@Composable
private fun settingsSummary(plan: RestorePlan, local: AppUiSettings): List<Pair<String, Boolean>> {
    val prefs = requireNotNull(plan.settings)
    val context = LocalContext.current
    val resources = LocalResources.current
    val target = when (val pull = prefs.pullTarget) {
        null -> stringResource(R.string.backup_pull_sync_keep_current)
        PullSyncTarget.Disabled -> stringResource(R.string.settings_pull_sync_disabled)
        PullSyncTarget.FirstDevice -> stringResource(R.string.settings_pull_sync_first)
        is PullSyncTarget.Specific -> pull.resolve(plan.devices)?.name.orEmpty()
    }
    val themeLabel = stringResource(
        when (prefs.theme) {
            ThemePreference.FOLLOW_SYSTEM -> R.string.backup_theme_system
            ThemePreference.LIGHT -> R.string.backup_theme_light
            ThemePreference.DARK -> R.string.backup_theme_dark
        },
    )
    val customPickerPackage = (prefs.picker as? FilePickerPreference.CustomApp)?.packageName
    val locale = resources.configuration.locales[0]
    val pickerProbe by produceState<CustomPickerProbeState>(
        initialValue = CustomPickerProbeState.Pending,
        key1 = customPickerPackage,
        key2 = locale,
    ) {
        value = CustomPickerProbeState.Pending
        if (customPickerPackage != null) {
            value = withContext(Dispatchers.IO) {
                FilePickerAppDiscovery.resolveAvailableCustomPicker(context, customPickerPackage)
                    ?.let(CustomPickerProbeState::Available)
                    ?: CustomPickerProbeState.Missing(customPickerPackage)
            }
        }
    }
    val retention = HistoryRetentionPolicy(prefs.historyMaxDays, prefs.historyMaxCount)
    val tighter = retention.isStricterThan(HistoryRetentionPolicy(local.historyMaxDays, local.historyMaxCount))
    val preview = customPickerPackage?.let { resolveCustomPickerPreview(it, pickerProbe) }
    val summary = RustUi.page(31, intArrayOf(
        (prefs.localDeviceName != null).bit(), (customPickerPackage != null).bit(),
        (prefs.picker != local.filePickerPreference).bit(), (preview?.showMissingWarning == true).bit(),
        (prefs.diagnosticLevel != local.diagnosticMinLevel).bit(), tighter.bit(),
        prefs.dynamicColor.bit(), Build.VERSION.SDK_INT,
    ))
    val colorLabel = stringResource(if (summary[0] != 0) R.string.color_seed_dynamic else prefs.colorSeed.labelRes)
    return summary.drop(1).map { id ->
        val text = when (id) {
            0 -> stringResource(R.string.backup_summary_device_name, checkNotNull(prefs.localDeviceName))
            1 -> stringResource(R.string.backup_summary_appearance, themeLabel, colorLabel)
            2 -> stringResource(R.string.backup_summary_language, stringResource(prefs.language.labelRes()))
            3 -> stringResource(R.string.backup_routes, target, stringResource(prefs.vpnRouting.labelRes()))
            4 -> stringResource(R.string.backup_picker_package, when (prefs.picker) {
                FilePickerPreference.SystemDocument -> stringResource(R.string.settings_file_picker_system_document)
                FilePickerPreference.SystemContent -> stringResource(R.string.settings_file_picker_system_content)
                is FilePickerPreference.CustomApp -> checkNotNull(preview).displayLabel
            })
            5 -> stringResource(R.string.backup_picker_missing)
            6 -> stringResource(R.string.backup_summary_log_level, prefs.diagnosticLevel.name)
            7 -> stringResource(R.string.backup_retention, formatRetentionDays(resources, prefs.historyMaxDays),
                formatRetentionCount(resources, prefs.historyMaxCount))
            else -> error("Unknown restore summary row")
        }
        text to (id == 5 || id == 7)
    }
}

internal data class CustomPickerPreview(
    val displayLabel: String,
    val showMissingWarning: Boolean,
)

internal sealed interface CustomPickerProbeState {
    data object Pending : CustomPickerProbeState
    data class Available(val app: InstalledFilePickerApp) : CustomPickerProbeState
    data class Missing(val packageName: String) : CustomPickerProbeState
}

internal fun resolveCustomPickerPreview(
    packageName: String,
    probeState: CustomPickerProbeState,
): CustomPickerPreview = when (probeState) {
    CustomPickerProbeState.Pending -> CustomPickerPreview(
        displayLabel = packageName,
        showMissingWarning = false,
    )

    is CustomPickerProbeState.Available -> CustomPickerPreview(
        displayLabel = if (probeState.app.packageName == packageName) {
            probeState.app.label
        } else {
            packageName
        },
        showMissingWarning = false,
    )

    is CustomPickerProbeState.Missing -> CustomPickerPreview(
        displayLabel = packageName,
        showMissingWarning = probeState.packageName == packageName,
    )
}

internal enum class RestoreRow { Origin, Warning, Settings, Select, Conflicts, Devices, Preferences }

internal fun restoreRows(backup: BackupContents, selection: RestoreSelection, plan: RestorePlan, failed: Boolean) =
    RustUi.page(17, intArrayOf(
        failed.bit(), plan.hasDeviceChanges.bit(), (backup.settings != null).bit(), backup.devices.size,
        plan.matches.size, selection.ids.size, plan.canApply.bit(), plan.skipped, (plan.settings != null).bit(),
    ))

@StringRes
internal fun skippedHint(hint: Int): Int? = when (hint) {
    1 -> R.string.backup_all_skipped_hint
    2 -> R.string.backup_all_skipped_devices_only_hint
    else -> null
}
