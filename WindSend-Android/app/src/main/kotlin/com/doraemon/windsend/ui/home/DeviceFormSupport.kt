package com.doraemon.windsend.ui.home

import com.doraemon.windsend.ui.rust.RustSurface
import com.doraemon.windsend.ui.rust.RustColumn
import com.doraemon.windsend.ui.rust.RustRow
import android.content.res.Resources
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.ButtonDefaults
import com.doraemon.windsend.ui.rust.RustIcon
import androidx.compose.material3.MaterialTheme
import com.doraemon.windsend.ui.rust.RustSwitch
import com.doraemon.windsend.ui.rust.RustText
import com.doraemon.windsend.ui.rust.RustTextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.ui.settings.DISABLED_CONTENT_ALPHA
import com.doraemon.windsend.R
import com.doraemon.windsend.runtime.RustRuntime
import com.doraemon.windsend.platform.UserErrorMessageMapper
import com.doraemon.windsend.protocol.crypto.AesGcmCipher
import com.doraemon.windsend.protocol.device.DeviceEndpoint
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.protocol.tls.CertificateInspector
import java.util.UUID

@Composable
internal fun AutoSelectSwitchRow(
    checked: Boolean,
    enabled: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    RustRow(
        modifier = Modifier
            .fillMaxWidth()
            .toggleable(
                value = checked,
                enabled = enabled,
                role = Role.Switch,
                onValueChange = onCheckedChange,
            )
            .padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        RustText(
            text = stringResource(R.string.pairing_auto_select_ip),
            style = MaterialTheme.typography.bodyMedium,
            color = if (enabled) {
                MaterialTheme.colorScheme.onSurface
            } else {
                MaterialTheme.colorScheme.onSurface.copy(alpha = DISABLED_CONTENT_ALPHA)
            },
            modifier = Modifier.weight(1f),
        )
        RustSwitch(checked = checked, enabled = enabled, onCheckedChange = null)
    }
}

internal data class StatusBannerAction(
    val label: String,
    val glyph: String? = null,
    val onClick: () -> Unit,
)

@Composable
internal fun StatusBanner(
    containerColor: Color,
    contentColor: Color,
    text: String,
    action: StatusBannerAction? = null,
) {
    RustSurface(
        color = containerColor,
        radius = 14.dp,
        modifier = Modifier.fillMaxWidth(),
    ) {
        RustColumn(
            modifier = Modifier
                .fillMaxWidth()
                .padding(
                    start = 12.dp,
                    end = 12.dp,
                    top = 10.dp,
                    bottom = if (action != null) 4.dp else 10.dp,
                ),
        ) {
            RustText(
                text = text,
                style = MaterialTheme.typography.bodySmall,
                color = contentColor,
            )
            if (action != null) {
                RustRow(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.End,
                ) {
                    RustTextButton(
                        onClick = action.onClick,
                        colors = ButtonDefaults.textButtonColors(contentColor = contentColor),
                        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
                    ) {
                        action.glyph?.let { glyph ->
                            RustIcon(
                                glyph = glyph,
                                contentDescription = null,
                                modifier = Modifier.size(15.dp),
                            )
                            Spacer(modifier = Modifier.width(6.dp))
                        }
                        RustText(
                            text = action.label,
                            style = MaterialTheme.typography.labelMedium,
                        )
                    }
                }
            }
        }
    }
}

internal fun mapDiscoveryFailureMessage(resources: Resources, err: Throwable): String {
    return UserErrorMessageMapper.formatThrowable(resources, err)
}

internal fun nameMatch(
    name: String,
    devices: List<DeviceProfile>,
    editingId: String? = null,
    trimExisting: Boolean = false,
): Int = RustRuntime.deviceName(
    name, devices.mapNotNull { device -> device.name.takeUnless { device.id == editingId } }.toTypedArray(), trimExisting,
)

internal fun nameError(match: Int): Int? = when (match) {
    -2 -> R.string.pairing_err_name_empty
    -1 -> null
    else -> R.string.pairing_err_name_duplicate
}

internal fun endpointError(host: String?, port: Int, optional: Boolean = false): Int? =
    when (RustRuntime.formEndpoint(host, port, optional)) {
        0 -> null
        2 -> R.string.pairing_err_port_invalid
        else -> R.string.pairing_err_host_empty
    }

internal fun validateManualDevice(
    resources: Resources,
    existingDevices: List<DeviceProfile>,
    editingId: String?,
    name: String,
    host: String,
    portText: String,
    secretKey: String,
    certPem: String,
    autoSelect: Boolean,
): Result<DeviceProfile> {
    val cleanName = name.trim()
    nameError(nameMatch(cleanName, existingDevices, editingId))?.let {
        return Result.failure(IllegalArgumentException(resources.getString(it)))
    }
    val port = portText.trim().toIntOrNull() ?: 0
    endpointError(host, port)?.let {
        return Result.failure(IllegalArgumentException(resources.getString(it)))
    }
    val endpoint = DeviceEndpoint.create(host, port)
    val cleanSecret = secretKey.trim()
    if (runCatching { AesGcmCipher.fromHex(cleanSecret) }.isFailure) {
        return Result.failure(IllegalArgumentException(resources.getString(R.string.pairing_err_secret_invalid)))
    }
    val cleanCert = certPem.trim()
    if (runCatching { CertificateInspector.parsePemCertificates(cleanCert) }.isFailure) {
        return Result.failure(IllegalArgumentException(resources.getString(R.string.pairing_err_cert_invalid)))
    }
    val existing = existingDevices.firstOrNull { it.id == editingId }
    val profile = existing?.copy(
        name = cleanName,
        ip = endpoint.host,
        port = endpoint.port,
        secretKeyHex = cleanSecret,
        trustedCertificatePem = cleanCert,
        autoSelect = autoSelect,
    ) ?: DeviceProfile(
        id = UUID.randomUUID().toString(),
        name = cleanName,
        ip = endpoint.host,
        port = endpoint.port,
        secretKeyHex = cleanSecret,
        trustedCertificatePem = cleanCert,
        autoSelect = autoSelect,
    )
    return Result.success(profile)
}
