package com.doraemon.windsend.ui.device

import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.groups
import com.doraemon.windsend.ui.rust.RustBox
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustLabelAction
import com.doraemon.windsend.ui.rust.RustPanel
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.CanvasTool
import androidx.annotation.StringRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import com.doraemon.windsend.ui.rust.rustScroll
import com.doraemon.windsend.ui.rust.RustDialog
import com.doraemon.windsend.ui.rust.RustRing
import androidx.compose.material3.ExperimentalMaterial3Api
import com.doraemon.windsend.ui.rust.RustDivider
import com.doraemon.windsend.ui.rust.RustIcon
import com.doraemon.windsend.ui.rust.RustIconButton
import com.doraemon.windsend.ui.rust.RustListItem
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustField
import com.doraemon.windsend.ui.rust.RustScaffold
import com.doraemon.windsend.ui.rust.RustThreadSlider
import com.doraemon.windsend.ui.rust.RustText
import com.doraemon.windsend.ui.rust.RustTextButton
import com.doraemon.windsend.ui.rust.RustTopBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.R
import com.doraemon.windsend.diagnostics.DiagnosticOperationContext
import com.doraemon.windsend.platform.UserErrorMessageMapper
import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.crypto.AesGcmCipher
import com.doraemon.windsend.protocol.device.DeviceEndpoint
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.protocol.relay.RelayKdfCache
import com.doraemon.windsend.protocol.relay.RelayPingResult
import com.doraemon.windsend.protocol.tls.CertificateInspector
import com.doraemon.windsend.shortcut.LauncherShortcuts
import com.doraemon.windsend.shortcut.ShortcutSettingsRow
import com.doraemon.windsend.ui.home.endpointError
import com.doraemon.windsend.ui.home.nameError
import com.doraemon.windsend.ui.home.nameMatch
import com.doraemon.windsend.ui.home.StatusBanner
import com.doraemon.windsend.ui.layout.centeredMaxContentWidth
import com.doraemon.windsend.ui.layout.withoutBottom
import com.doraemon.windsend.ui.settings.SettingsSectionCard
import com.doraemon.windsend.ui.settings.SwitchSettingRow
import com.doraemon.windsend.ui.settings.listItemColorsForEnabled
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch

private enum class PushRelayStatus {
    IDLE,
    PUSHING,
    SUCCESS,
    FAILED,
}

private enum class InlineFieldEdit {
    NAME,
    HOST,
    PORT,
    SECRET,
}

private enum class DeviceSection(val title: Int?) {
    Connection(R.string.device_settings_section_connection),
    Relay(R.string.device_settings_section_relay),
    Threads(R.string.device_settings_section_transfer),
    Shortcut(null),
    Actions(R.string.device_settings_section_actions),
}

private class ConnectionField(val action: UiAction, val value: String)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun DeviceSettingsScreen(
    shortcuts: LauncherShortcuts,
    device: DeviceProfile?,
    existingDevices: List<DeviceProfile>,
    nextDiagnosticOpId: () -> String,
    onRecordActionFailure: (deviceId: String, opId: String, err: Throwable) -> Unit,
    onOpenDiagnostics: (String) -> Unit,
    onBack: () -> Unit,
    onUpdateDevice: (deviceId: String, transform: (DeviceProfile) -> DeviceProfile) -> Unit,
    onOpenCertificateDetail: (String) -> Unit,
    onTestRelay: suspend (host: String, port: Int, secretKey: String?, cachedKdf: RelayKdfCache?) -> RelayPingResult,
    onPushRelayConfig: suspend (DeviceProfile) -> Unit,
) {
    val layoutDirection = LocalLayoutDirection.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()

    if (device == null) {
        MissingDevice(R.string.device_settings_title, onBack)
        return
    }

    var activeFieldDialog by remember { mutableStateOf<InlineFieldEdit?>(null) }
    var showRelayConfigDialog by remember { mutableStateOf(false) }
    var showRelayInfoDialog by remember { mutableStateOf(false) }
    var pushStatus by remember(device.id) { mutableStateOf(PushRelayStatus.IDLE) }
    var pushMessage by remember(device.id) { mutableStateOf<String?>(null) }
    var pushFailedOpId by remember(device.id) { mutableStateOf<String?>(null) }

    fun updateDevice(transform: (DeviceProfile) -> DeviceProfile) {
        onUpdateDevice(device.id, transform)
    }

    fun resetPushStatus() {
        pushStatus = PushRelayStatus.IDLE
        pushMessage = null
        pushFailedOpId = null
    }

    val certSubtitle = remember(device.trustedCertificatePem) {
        runCatching {
            val summary = CertificateInspector.inspect(device.trustedCertificatePem)
            summary.commonName?.takeIf { it.isNotBlank() } ?: summary.subjectDn
        }.getOrNull()
    }

    val page = RustUi.page(11, intArrayOf(
        device.hasDirectEndpoint.bit(), device.enableRelay.bit(), device.isRelayOnly.bit(),
        (device.relayEndpointOrNull != null).bit(), (pushStatus == PushRelayStatus.PUSHING).bit(),
        device.ip.isNotBlank().bit(), device.canUseRelay.bit(),
    ))
    val sections = page.groups(5) { it }
    RustScaffold(
        topBar = {
            RustTopBar(
                title = { RustText(stringResource(R.string.device_settings_title)) },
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
                    .padding(
                        start = 16.dp,
                        top = 16.dp,
                        end = 16.dp,
                        bottom = 16.dp + innerPadding.calculateBottomPadding(),
                    ),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                for ((id, rows) in sections) {
                    val section = DeviceSection.entries[id]
                    section.title?.let { SectionHeader(stringResource(it)) }
                    SettingsSectionCard {
                        when (section) {
                            DeviceSection.Connection -> {
                                val host = when (page[0]) {
                                    0 -> device.ip
                                    1 -> stringResource(R.string.device_settings_host_empty_relay_only)
                                    else -> stringResource(R.string.device_settings_relay_not_configured)
                                }
                                val fields = rows.map { row ->
                                    when (row) {
                                        0 -> ConnectionField(UiAction("edit", stringResource(R.string.pairing_field_name)) {
                                            activeFieldDialog = InlineFieldEdit.NAME
                                        }, device.name)
                                        1 -> ConnectionField(UiAction("screen", stringResource(R.string.pairing_field_host)) {
                                            activeFieldDialog = InlineFieldEdit.HOST
                                        }, host)
                                        2 -> ConnectionField(UiAction("ping", stringResource(R.string.pairing_field_port)) {
                                            activeFieldDialog = InlineFieldEdit.PORT
                                        }, device.port.toString())
                                        3 -> ConnectionField(UiAction("key", stringResource(R.string.pairing_field_secret)) {
                                            activeFieldDialog = InlineFieldEdit.SECRET
                                        }, maskSecretKey(device.secretKeyHex))
                                        4 -> ConnectionField(UiAction("cert", stringResource(R.string.cert_detail_title)) {
                                            onOpenCertificateDetail(device.id)
                                        }, certSubtitle ?: stringResource(R.string.device_settings_cert_not_set))
                                        else -> error("Unknown connection field")
                                    }
                                }
                                ConnectionFields(fields)
                                RustDivider()
                                SwitchSettingRow(
                                    glyph = "radar",
                                    headlineText = stringResource(R.string.pairing_auto_select_ip),
                                    checked = device.autoSelect,
                                    enabled = page[1] != 0,
                                    onCheckedChange = { checked -> updateDevice { it.copy(autoSelect = checked) } },
                                )
                            }
                            DeviceSection.Relay -> {
                                val relaySwitchEnabled = page[2] != 0
                                SwitchSettingRow(
                                    glyph = "info",
                                    info = UiAction("info", stringResource(R.string.device_settings_relay_info_title)) {
                                        showRelayInfoDialog = true
                                    },
                                    headlineText = stringResource(R.string.device_settings_relay_enable),
                                    supportingText = stringResource(if (!relaySwitchEnabled)
                                        R.string.device_settings_relay_disable_needs_host
                                        else R.string.device_settings_relay_enable_subtitle),
                                    checked = device.enableRelay,
                                    enabled = relaySwitchEnabled,
                                    onCheckedChange = { enabled ->
                                        if (!canToggleRelayEnabled(device, enabled) || enabled == device.enableRelay) {
                                            return@SwitchSettingRow
                                        }
                                        resetPushStatus()
                                        updateDevice { current -> applyRelayEnabledToggle(current, enabled) }
                                    },
                                )
                                RustDivider()
                                SwitchSettingRow(
                                    glyph = "cloud",
                                    headlineText = stringResource(R.string.device_settings_relay_force),
                                    supportingText = stringResource(R.string.device_settings_relay_force_subtitle),
                                    checked = device.onlyUseRelay,
                                    enabled = page[3] != 0,
                                    onCheckedChange = { forced -> updateDevice { it.copy(onlyUseRelay = forced) } },
                                )
                                RustDivider()
                                RustListItem(
                                    modifier = Modifier.clickable(enabled = page[3] != 0) { showRelayConfigDialog = true },
                                    colors = listItemColorsForEnabled(page[3] != 0),
                                    leadingContent = { RustIcon("link", contentDescription = null) },
                                    headlineContent = { RustText(stringResource(R.string.device_settings_relay_server)) },
                                    supportingContent = {
                                        RustText(
                                            text = device.relayServerAddress.ifBlank {
                                                stringResource(R.string.device_settings_relay_not_configured)
                                            },
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    },
                                    trailingContent = { RustIcon("chevron_right", contentDescription = null) },
                                )
                                RustDivider()
                                val canPushRelay = page[4] != 0
                                RustListItem(
                                    modifier = Modifier.clickable(enabled = canPushRelay) {
                                        pushStatus = PushRelayStatus.PUSHING
                                        pushMessage = null
                                        pushFailedOpId = null
                                        val opId = nextDiagnosticOpId()
                                        scope.launch(DiagnosticOperationContext(opId)) {
                                            try {
                                                onPushRelayConfig(device)
                                                pushStatus = PushRelayStatus.SUCCESS
                                                pushMessage = resources.getString(
                                                    R.string.device_settings_relay_push_success,
                                                )
                                            } catch (err: CancellationException) {
                                                throw err
                                            } catch (err: Throwable) {
                                                if (err !is ProtocolException) {
                                                    onRecordActionFailure(device.id, opId, err)
                                                }
                                                pushStatus = PushRelayStatus.FAILED
                                                pushFailedOpId = opId
                                                pushMessage = UserErrorMessageMapper.formatThrowable(resources, err)
                                            }
                                        }
                                    },
                                    colors = listItemColorsForEnabled(canPushRelay),
                                    leadingContent = { RustIcon("send", contentDescription = null) },
                                    headlineContent = { RustText(stringResource(R.string.device_settings_relay_push)) },
                                    supportingContent = {
                                        val supportingColor = when {
                                            !canPushRelay && pushStatus == PushRelayStatus.IDLE ->
                                                MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f)

                                            pushStatus == PushRelayStatus.FAILED -> MaterialTheme.colorScheme.error
                                            pushStatus == PushRelayStatus.SUCCESS -> MaterialTheme.colorScheme.primary
                                            else -> MaterialTheme.colorScheme.onSurfaceVariant
                                        }
                                        RustColumn {
                                            RustText(
                                                text = pushMessage ?: stringResource(R.string.device_settings_relay_push_subtitle),
                                                color = supportingColor,
                                            )
                                            val failedOpId = pushFailedOpId
                                            if (pushStatus == PushRelayStatus.FAILED && !failedOpId.isNullOrBlank()) {
                                                RustTextButton(
                                                    onClick = { onOpenDiagnostics(failedOpId) },
                                                    contentPadding = PaddingValues(horizontal = 0.dp, vertical = 2.dp),
                                                ) {
                                                    RustIcon(
                                                        glyph = "bug_report",
                                                        contentDescription = null,
                                                        modifier = Modifier.size(16.dp),
                                                    )
                                                    Spacer(modifier = Modifier.width(6.dp))
                                                    RustText(stringResource(R.string.feedback_action_diagnostics))
                                                }
                                            }
                                        }
                                    },
                                    trailingContent = {
                                        when (pushStatus) {
                                            PushRelayStatus.PUSHING -> RustRing(
                                                modifier = Modifier.size(20.dp),
                                                strokeWidth = 2.dp,
                                            )

                                            PushRelayStatus.SUCCESS -> RustIcon(
                                                glyph = "check",
                                                contentDescription = null,
                                                tint = MaterialTheme.colorScheme.primary,
                                            )

                                            PushRelayStatus.FAILED -> RustIcon(
                                                glyph = "warning",
                                                contentDescription = null,
                                                tint = MaterialTheme.colorScheme.error,
                                            )

                                            PushRelayStatus.IDLE -> RustIcon(
                                                glyph = "send",
                                                contentDescription = stringResource(R.string.device_settings_relay_push),
                                            )
                                        }
                                    },
                                )
                            }
                            DeviceSection.Threads -> rows.forEachIndexed { index, row ->
                                if (index > 0) RustDivider()
                                val upload = row == 0
                                ThreadSliderRow(
                                    labelRes = if (upload) R.string.device_settings_upload_threads else R.string.device_settings_download_threads,
                                    value = if (upload) device.uploadThreads else device.downloadThreads,
                                    onValueChangeFinished = { count ->
                                        updateDevice { if (upload) it.copy(uploadThreads = count) else it.copy(downloadThreads = count) }
                                    },
                                )
                            }
                            DeviceSection.Shortcut -> ShortcutSettingsRow(shortcuts, existingDevices, device)
                            DeviceSection.Actions -> rows.forEachIndexed { index, row ->
                                if (index > 0) RustDivider()
                                val (glyph, label, checked) = when (row) {
                                    0 -> Triple("content_copy", R.string.device_action_copy, device.actionCopy)
                                    1 -> Triple("content_paste", R.string.device_action_push, device.actionPasteText)
                                    else -> Triple("file_present", R.string.device_action_transfer_file, device.actionPasteFile)
                                }
                                SwitchSettingRow(
                                    glyph = glyph,
                                    headlineText = stringResource(label),
                                    checked = checked,
                                    onCheckedChange = { enabled ->
                                        updateDevice {
                                            when (row) {
                                                0 -> it.copy(actionCopy = enabled)
                                                1 -> it.copy(actionPasteText = enabled)
                                                else -> it.copy(actionPasteFile = enabled)
                                            }
                                        }
                                    },
                                )
                            }
                        }
                    }
                }
            }
        }
    }

    activeFieldDialog?.let { field ->
        EditSingleFieldDialog(
            field = field,
            device = device,
            existingDevices = existingDevices,
            onSave = { transform ->
                activeFieldDialog = null
                updateDevice(transform)
            },
            onDismiss = { activeFieldDialog = null },
        )
    }

    if (showRelayConfigDialog) {
        RelayConfigDialog(
            device = device,
            nextDiagnosticOpId = nextDiagnosticOpId,
            onTestRelay = onTestRelay,
            onSave = { address, secret, cache ->
                showRelayConfigDialog = false
                resetPushStatus()
                updateDevice { current ->
                    current.withRelayServer(serverAddress = address, secretKey = secret, kdfCache = cache)
                }
            },
            onOpenDiagnostics = { opId ->
                showRelayConfigDialog = false
                onOpenDiagnostics(opId)
            },
            onDismiss = { showRelayConfigDialog = false },
        )
    }

    if (showRelayInfoDialog) {
        RustDialog(
            onDismissRequest = { showRelayInfoDialog = false },
            title = { RustText(stringResource(R.string.device_settings_relay_info_title)) },
            text = { RustText(stringResource(R.string.device_settings_relay_info_body)) },
            confirmButton = {
                RustLabelAction(stringResource(R.string.common_close), onClick = { showRelayInfoDialog = false })
            },
        )
    }
}

@Composable
private fun ConnectionFields(fields: List<ConnectionField>) =
    RustPanel("connection", fields = fields.map { it.value }, actions = fields.map { it.action })

@Composable
private fun ThreadSliderRow(
    @StringRes labelRes: Int,
    value: Int,
    onValueChangeFinished: (Int) -> Unit,
) {
    RustColumn(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp, vertical = 12.dp),
    ) {
        RustThreadSlider(
            value, DeviceProfile.MIN_TRANSFER_THREADS..DeviceProfile.MAX_TRANSFER_THREADS, onValueChangeFinished,
        ) { threads ->
            RustText(text = stringResource(labelRes, threads), style = MaterialTheme.typography.bodyLarge)
        }
    }
}

@Composable
private fun EditSingleFieldDialog(
    field: InlineFieldEdit,
    device: DeviceProfile,
    existingDevices: List<DeviceProfile>,
    onSave: ((DeviceProfile) -> DeviceProfile) -> Unit,
    onDismiss: () -> Unit,
) {
    val resources = LocalResources.current
    var draft by remember(field, device.id) {
        mutableStateOf(
            when (field) {
                InlineFieldEdit.NAME -> device.name
                InlineFieldEdit.HOST -> device.ip
                InlineFieldEdit.PORT -> device.port.toString()
                InlineFieldEdit.SECRET -> device.secretKeyHex
            },
        )
    }
    var obscureSecret by remember { mutableStateOf(true) }
    var errorMsg by remember { mutableStateOf<String?>(null) }

    val titleRes = when (field) {
        InlineFieldEdit.NAME -> R.string.pairing_field_name
        InlineFieldEdit.HOST -> R.string.pairing_field_host
        InlineFieldEdit.PORT -> R.string.pairing_field_port
        InlineFieldEdit.SECRET -> R.string.pairing_field_secret
    }

    RustDialog(
        onDismissRequest = onDismiss,
        title = { RustText(stringResource(titleRes)) },
        text = {
            RustColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                if (field == InlineFieldEdit.HOST && device.canUseRelay) {
                    RustText(
                        text = stringResource(R.string.device_settings_host_optional_hint),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                RustField(
                    value = draft,
                    onValueChange = { next ->
                        draft = if (field == InlineFieldEdit.PORT) next.filter(Char::isDigit) else next
                        errorMsg = null
                    },
                    singleLine = true,
                    keyboardOptions = when (field) {
                        InlineFieldEdit.PORT -> KeyboardOptions(
                            keyboardType = KeyboardType.Number,
                            autoCorrectEnabled = false,
                        )

                        InlineFieldEdit.HOST -> KeyboardOptions(
                            keyboardType = KeyboardType.Uri,
                            autoCorrectEnabled = false,
                        )

                        InlineFieldEdit.SECRET -> KeyboardOptions(
                            keyboardType = KeyboardType.Password,
                            autoCorrectEnabled = false,
                        )

                        InlineFieldEdit.NAME -> KeyboardOptions.Default
                    },
                    visualTransformation = if (field == InlineFieldEdit.SECRET && obscureSecret) {
                        PasswordVisualTransformation()
                    } else {
                        VisualTransformation.None
                    },
                    trailingIcon = if (field == InlineFieldEdit.SECRET) {
                        {
                            RustIconButton(onClick = { obscureSecret = !obscureSecret }) {
                                RustIcon(
                                    glyph = if (obscureSecret) "visibility" else "visibility_off",
                                    contentDescription = stringResource(
                                        if (obscureSecret) {
                                            R.string.pairing_toggle_secret_show
                                        } else {
                                            R.string.pairing_toggle_secret_hide
                                        },
                                    ),
                                )
                            }
                        }
                    } else {
                        null
                    },
                    modifier = Modifier.fillMaxWidth(),
                )
                errorMsg?.let { msg ->
                    StatusBanner(
                        containerColor = MaterialTheme.colorScheme.errorContainer,
                        contentColor = MaterialTheme.colorScheme.onErrorContainer,
                        text = msg,
                    )
                }
            }
        },
        dismissButton = {
            RustLabelAction(stringResource(R.string.common_cancel), onClick = onDismiss)
        },
        confirmButton = {
            RustLabelAction(
                label = stringResource(R.string.common_save),
                style = "filled", onClick = {
                    val trimmed = draft.trim()
                    when (field) {
                        InlineFieldEdit.NAME -> {
                            val failure = nameError(nameMatch(trimmed, existingDevices, device.id))
                            if (failure != null) errorMsg = resources.getString(failure)
                            else onSave { it.copy(name = trimmed) }
                        }

                        InlineFieldEdit.HOST -> {
                            val failure = endpointError(trimmed, device.port, optional = device.canUseRelay)
                            if (failure != null) {
                                errorMsg = resources.getString(R.string.pairing_err_host_empty)
                            } else {
                                val host = if (trimmed.isEmpty()) "" else DeviceEndpoint.create(trimmed, device.port).host
                                onSave { it.copy(ip = host) }
                            }
                        }

                        InlineFieldEdit.PORT -> {
                            val port = trimmed.toIntOrNull() ?: 0
                            val failure = endpointError(null, port)
                            if (failure != null) errorMsg = resources.getString(failure)
                            else onSave { it.copy(port = port) }
                        }

                        InlineFieldEdit.SECRET -> {
                            if (runCatching { AesGcmCipher.fromHex(trimmed) }.isFailure) {
                                errorMsg = resources.getString(R.string.pairing_err_secret_invalid)
                            } else {
                                onSave { it.copy(secretKeyHex = trimmed) }
                            }
                        }
                    }
                },
            )
        },
    )
}

@Composable
private fun SectionHeader(title: String) {
    RustText(
        text = title,
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.padding(horizontal = 4.dp),
    )
}

private fun maskSecretKey(hex: String): String {
    if (hex.length <= 8) return "••••"
    return "${hex.take(4)}••••••••${hex.takeLast(4)}"
}

/**
 * Prevents creating a zombie device with neither a direct LAN endpoint nor relay enabled.
 */
internal fun canToggleRelayEnabled(device: DeviceProfile, targetEnabled: Boolean): Boolean {
    return targetEnabled || device.hasDirectEndpoint
}

internal fun applyRelayEnabledToggle(device: DeviceProfile, targetEnabled: Boolean): DeviceProfile {
    if (!canToggleRelayEnabled(device, targetEnabled)) return device
    return device.copy(
        enableRelay = targetEnabled,
        onlyUseRelay = if (targetEnabled) device.onlyUseRelay else false,
    )
}
