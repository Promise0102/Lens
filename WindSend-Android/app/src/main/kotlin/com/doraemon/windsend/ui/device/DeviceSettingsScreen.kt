package com.doraemon.windsend.ui.device

import androidx.compose.runtime.saveable.rememberSaveable
import com.doraemon.windsend.ui.settings.SettingsRows
import com.doraemon.windsend.ui.settings.ShowPreferences
import com.doraemon.windsend.shortcut.ShortcutSheet
import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.PanelRow
import com.doraemon.windsend.ui.rust.Prompt
import com.doraemon.windsend.ui.rust.ShowPrompt
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.confirmationPrompt
import com.doraemon.windsend.ui.rust.PromptNode
import com.doraemon.windsend.ui.rust.Fields
import com.doraemon.windsend.ui.rust.Field
import com.doraemon.windsend.ui.rust.FieldId
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.rust.groups
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalResources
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
import com.doraemon.windsend.ui.home.endpointError
import com.doraemon.windsend.ui.home.nameError
import com.doraemon.windsend.ui.home.nameMatch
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
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()

    if (device == null) {
        MissingDevice(R.string.device_settings_title, onBack)
        return
    }

    var activeFieldDialog by remember(device.id) { mutableStateOf<InlineFieldEdit?>(null) }
    var showRelayConfigDialog by remember(device.id) { mutableStateOf(false) }
    var showRelayInfoDialog by remember(device.id) { mutableStateOf(false) }
    val pushOwner = remember(device.id, device.enableRelay, device.relayServerAddress, device.relaySecretKey) { Any() }
    var pushStatus by remember(pushOwner) { mutableStateOf(PushRelayStatus.IDLE) }
    var pushMessage by remember(pushOwner) { mutableStateOf<String?>(null) }
    var pushFailedOpId by remember(pushOwner) { mutableStateOf<String?>(null) }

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
    var editingShortcut by rememberSaveable(device.id) { mutableStateOf(false) }
    val panel = SettingsRows(resources)
    with(panel) {
        for ((id, rows) in sections) {
            val section = DeviceSection.entries[id]
            section.title?.let(::heading)
            when (section) {
                DeviceSection.Connection -> {
                    val host = when (page[0]) {
                        0 -> device.ip
                        1 -> resources.getString(R.string.device_settings_host_empty_relay_only)
                        else -> resources.getString(R.string.device_settings_relay_not_configured)
                    }
                    val fields = rows.map { row ->
                        when (row) {
                            0 -> ConnectionField(UiAction("edit", resources.getString(R.string.pairing_field_name)) {
                                activeFieldDialog = InlineFieldEdit.NAME
                            }, device.name)
                            1 -> ConnectionField(UiAction("screen", resources.getString(R.string.pairing_field_host)) {
                                activeFieldDialog = InlineFieldEdit.HOST
                            }, host)
                            2 -> ConnectionField(UiAction("ping", resources.getString(R.string.pairing_field_port)) {
                                activeFieldDialog = InlineFieldEdit.PORT
                            }, device.port.toString())
                            3 -> ConnectionField(UiAction("key", resources.getString(R.string.pairing_field_secret)) {
                                activeFieldDialog = InlineFieldEdit.SECRET
                            }, maskSecretKey(device.secretKeyHex))
                            4 -> ConnectionField(UiAction("cert", resources.getString(R.string.cert_detail_title)) {
                                onOpenCertificateDetail(device.id)
                            }, certSubtitle ?: resources.getString(R.string.device_settings_cert_not_set))
                            else -> error("Unknown connection field")
                        }
                    }
                    connection(fields.map { it.action }, fields.map { it.value })
                    toggle(R.string.pairing_auto_select_ip, "radar", device.autoSelect, enabled = page[1] != 0) { enabled ->
                        updateDevice { it.copy(autoSelect = enabled) }
                    }
                }
                DeviceSection.Relay -> {
                    val relaySwitchEnabled = page[2] != 0
                    toggle(R.string.device_settings_relay_enable, "info", device.enableRelay,
                        resources.getString(if (!relaySwitchEnabled) R.string.device_settings_relay_disable_needs_host
                            else R.string.device_settings_relay_enable_subtitle), enabled = relaySwitchEnabled,
                        info = UiAction("info", resources.getString(R.string.device_settings_relay_info_title)) {
                            showRelayInfoDialog = true
                        }) { enabled ->
                        if (canToggleRelayEnabled(device, enabled) && enabled != device.enableRelay) {
                            resetPushStatus()
                            updateDevice { current -> applyRelayEnabledToggle(current, enabled) }
                        }
                    }
                    toggle(R.string.device_settings_relay_force, "cloud", device.onlyUseRelay,
                        resources.getString(R.string.device_settings_relay_force_subtitle), enabled = page[3] != 0) { forced ->
                        updateDevice { it.copy(onlyUseRelay = forced) }
                    }
                    navigate(R.string.device_settings_relay_server, "link",
                        device.relayServerAddress.ifBlank { resources.getString(R.string.device_settings_relay_not_configured) },
                        enabled = page[3] != 0) { showRelayConfigDialog = true }
                    val failed = pushStatus == PushRelayStatus.FAILED
                    val success = pushStatus == PushRelayStatus.SUCCESS
                    navigate(R.string.device_settings_relay_push, if (failed) "warning" else if (success) "check" else "send",
                        pushMessage ?: resources.getString(R.string.device_settings_relay_push_subtitle),
                        enabled = page[4] != 0, error = failed, success = success) {
                        if (pushStatus == PushRelayStatus.PUSHING) return@navigate
                        pushStatus = PushRelayStatus.PUSHING
                        pushMessage = null
                        pushFailedOpId = null
                        val opId = nextDiagnosticOpId()
                        scope.launch(DiagnosticOperationContext(opId)) {
                            try {
                                onPushRelayConfig(device)
                                pushStatus = PushRelayStatus.SUCCESS
                                pushMessage = resources.getString(R.string.device_settings_relay_push_success)
                            } catch (err: CancellationException) {
                                throw err
                            } catch (err: Throwable) {
                                if (err !is ProtocolException) onRecordActionFailure(device.id, opId, err)
                                pushStatus = PushRelayStatus.FAILED
                                pushFailedOpId = opId
                                pushMessage = UserErrorMessageMapper.formatThrowable(resources, err)
                            }
                        }
                    }
                    if (pushStatus == PushRelayStatus.PUSHING) busy()
                    val failure = pushFailedOpId
                    if (failed && !failure.isNullOrBlank()) {
                        navigate(R.string.feedback_action_diagnostics, "bug_report", "") { onOpenDiagnostics(failure) }
                    }
                }
                DeviceSection.Threads -> for (row in rows) {
                    val upload = row == 0
                    threads(if (upload) R.string.device_settings_upload_threads else R.string.device_settings_download_threads,
                        if (upload) device.uploadThreads else device.downloadThreads) { count ->
                        updateDevice { if (upload) it.copy(uploadThreads = count) else it.copy(downloadThreads = count) }
                    }
                }
                DeviceSection.Shortcut -> navigate(R.string.shortcut_menu, "push_pin_outlined",
                    resources.getString(R.string.shortcut_direct_hint, device.name)) { editingShortcut = true }
                DeviceSection.Actions -> for (row in rows) {
                    val (glyph, label, checked) = when (row) {
                        0 -> Triple("content_copy", R.string.device_action_copy, device.actionCopy)
                        1 -> Triple("content_paste", R.string.device_action_push, device.actionPasteText)
                        else -> Triple("file_present", R.string.device_action_transfer_file, device.actionPasteFile)
                    }
                    toggle(label, glyph, checked) { enabled ->
                        updateDevice {
                            when (row) {
                                0 -> it.copy(actionCopy = enabled)
                                1 -> it.copy(actionPasteText = enabled)
                                else -> it.copy(actionPasteFile = enabled)
                            }
                        }
                    }
                }
            }
        }
    }
    ShowPreferences(R.string.device_settings_title, onBack, panel, device.id)
    if (editingShortcut) ShortcutSheet(shortcuts, existingDevices, device) { editingShortcut = false }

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
        val close = { showRelayInfoDialog = false }
        ShowPrompt(Prompt(close, resources.getString(R.string.device_settings_relay_info_title),
            resources.getString(R.string.device_settings_relay_info_body),
            listOf(UiAction("filled", resources.getString(R.string.common_close), tap = close))))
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
    var errorMsg by remember { mutableStateOf<String?>(null) }

    val titleRes = when (field) {
        InlineFieldEdit.NAME -> R.string.pairing_field_name
        InlineFieldEdit.HOST -> R.string.pairing_field_host
        InlineFieldEdit.PORT -> R.string.pairing_field_port
        InlineFieldEdit.SECRET -> R.string.pairing_field_secret
    }

    val input = when (field) {
        InlineFieldEdit.NAME -> FieldId.Name
        InlineFieldEdit.HOST -> FieldId.Host
        InlineFieldEdit.PORT -> FieldId.Port
        InlineFieldEdit.SECRET -> FieldId.Secret
    }
    val message = if (field == InlineFieldEdit.HOST && device.canUseRelay)
        resources.getString(R.string.device_settings_host_optional_hint) else ""
    val entries = buildList<PromptNode> {
        add(Fields(Field(input, titleRes, draft) { next ->
            draft = if (field == InlineFieldEdit.PORT) next.filter(Char::isDigit) else next
            errorMsg = null
        }))
        errorMsg?.let { add(PanelRow("summary", it, error = true)) }
    }
    ShowPrompt(resources.confirmationPrompt(titleRes, message, R.string.common_save, onDismiss,
        rows = entries, owner = field) {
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
    })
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
