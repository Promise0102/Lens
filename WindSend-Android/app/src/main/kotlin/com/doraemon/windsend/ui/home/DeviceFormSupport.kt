package com.doraemon.windsend.ui.home

import android.content.res.Resources
import com.doraemon.windsend.R
import com.doraemon.windsend.runtime.RustRuntime
import com.doraemon.windsend.platform.UserErrorMessageMapper
import com.doraemon.windsend.protocol.crypto.AesGcmCipher
import com.doraemon.windsend.protocol.device.DeviceEndpoint
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.protocol.tls.CertificateInspector
import java.util.UUID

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
