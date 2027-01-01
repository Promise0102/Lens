package com.doraemon.windsend.protocol.client

import com.doraemon.windsend.diagnostics.DiagnosticClock
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticRecorder
import com.doraemon.windsend.diagnostics.DiagnosticStage
import com.doraemon.windsend.diagnostics.SystemDiagnosticClock
import com.doraemon.windsend.diagnostics.currentDiagnosticOpId
import com.doraemon.windsend.protocol.ProtocolException
import com.doraemon.windsend.protocol.RustProtocol
import com.doraemon.windsend.protocol.crypto.AesGcmCipher
import com.doraemon.windsend.protocol.crypto.AuthHeaderGenerator
import com.doraemon.windsend.protocol.device.DeviceEndpoint
import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.protocol.device.DeviceRuntimeRegistry
import com.doraemon.windsend.protocol.device.LanAddressClassifier
import com.doraemon.windsend.protocol.device.NetworkEnvironmentProvider
import com.doraemon.windsend.protocol.relay.RelayTransportConnector
import com.doraemon.windsend.protocol.relay.RelayTunnelPurpose
import com.doraemon.windsend.protocol.tls.TlsConnectionFactory
import com.doraemon.windsend.protocol.tls.TlsTrustPolicy
import com.doraemon.windsend.protocol.transfer.ConnectionMode
import com.doraemon.windsend.protocol.transfer.ConnectionPreference
import com.doraemon.windsend.protocol.transfer.OpenedSession
import com.doraemon.windsend.protocol.transfer.SessionConnector
import com.doraemon.windsend.protocol.transfer.SessionRequest
import com.doraemon.windsend.protocol.transport.NetworkResult
import com.doraemon.windsend.protocol.transport.RouteHint
import com.doraemon.windsend.protocol.transport.map
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import java.time.Clock

/**
 * Network-aware, LAN-first session router uniting direct pinned TLS and cross-network Relay.
 *
 * High-frequency LAN protection guarantees:
 * 1. When `profile.canUseRelay` is false, executes the pure direct TLS path with zero extra logic.
 * 2. On cellular-only networks (`!hasLanTransport`) with a private LAN IP, skips the guaranteed-to-fail
 *    2s LAN TCP timeout and dials Relay immediately.
 * 3. Any network change increments `networkGeneration`, immediately invalidating cached direct-failure
 *    state so returning to home Wi-Fi never stays stuck on slow Relay.
 * 4. Even on the same network, direct-failure caching expires after [directFailureTtlMs] (45s) and
 *    large transfers (`preferDirectFirst = true`) always re-probe Direct LAN first.
 * 5. When Direct falls back to Relay on a LAN-capable network, notifies [onDirectFallbackToRelay]
 *    so DHCP IP changes heal asynchronously without blocking the user's current action.
 */
class TransportRouter(
    private val directConnector: TlsConnectionFactory,
    private val relayConnector: RelayTransportConnector?,
    private val runtimeRegistry: DeviceRuntimeRegistry,
    private val networkEnvironment: NetworkEnvironmentProvider = NetworkEnvironmentProvider.DefaultLan,
    private val diagnostics: DiagnosticRecorder,
    private val ioDispatcher: CoroutineDispatcher = Dispatchers.IO,
    private val wallClock: Clock = Clock.systemUTC(),
    private val diagnosticClock: DiagnosticClock = SystemDiagnosticClock,
    private val directFailureTtlMs: Long = com.doraemon.windsend.protocol.device.DeviceConnectionState.DEFAULT_DIRECT_FAILURE_TTL_MS,
) {
    suspend fun openDirectSession(
        endpoint: DeviceEndpoint,
        secretKeyHex: String,
        tlsPolicy: TlsTrustPolicy.PinnedCa,
        localDeviceName: String,
        connectTimeoutMs: Int = ClientTimeouts.DEFAULT_CONNECT_TIMEOUT_MS,
        hint: RouteHint? = null,
    ): NetworkResult<WindSendSession> {
        val cipher = AesGcmCipher.fromHex(secretKeyHex)
        val authGenerator = AuthHeaderGenerator(cipher = cipher, clock = wallClock)
        return directConnector.connect(
            endpoint = endpoint,
            trustPolicy = tlsPolicy,
            connectTimeoutMs = connectTimeoutMs,
            hint = hint,
        ).map { connection ->
            WindSendSession(connection, localDeviceName, endpoint.host, cipher, authGenerator, ioDispatcher)
        }
    }

    suspend fun openSession(
        profile: DeviceProfile,
        localDeviceName: String,
        preference: ConnectionPreference = ConnectionPreference.AUTO,
        preferDirectFirst: Boolean = false,
        timeouts: ClientTimeouts = ClientTimeouts(),
        onDirectFallbackToRelay: (DeviceProfile) -> Unit = {},
    ): OpenedSession {
        return openRoute(profile, localDeviceName, preference.ordinal, preferDirectFirst, timeouts, onDirectFallbackToRelay)
    }

    fun sessionConnector(
        profile: DeviceProfile,
        localDeviceName: String,
        preferDirectFirst: Boolean = false,
        timeouts: ClientTimeouts = ClientTimeouts(),
        onDirectFallbackToRelay: (DeviceProfile) -> Unit = {},
    ): SessionConnector = SessionConnector { request ->
        openRoute(
            profile, localDeviceName, (request as? SessionRequest.Required)?.preference?.ordinal ?: EXPAND_RELAY,
            preferDirectFirst, timeouts, onDirectFallbackToRelay,
        )
    }

    private suspend fun openRoute(
        profile: DeviceProfile,
        localDeviceName: String,
        preference: Int,
        preferDirectFirst: Boolean,
        timeouts: ClientTimeouts,
        onDirectFallbackToRelay: (DeviceProfile) -> Unit,
    ): OpenedSession {
        val canRelay = profile.canUseRelay && relayConnector != null
        val initial = RustProtocol.initialRoute(preference, canRelay, profile.isRelayOnly)
        // A fixed route never samples network state. Only AUTO with two candidates
        // needs the network snapshot and the direct-failure cache.
        val network = if (initial == NEED_NETWORK) networkEnvironment.snapshot() else null
        val route = if (network == null) initial else RustProtocol.route(
            canRelay, profile.isRelayOnly, network.hasLanTransport,
            !network.hasLanTransport && LanAddressClassifier.isPrivateLanHost(profile.ip),
            preferDirectFirst,
            !preferDirectFirst && runtimeRegistry.stateFor(profile.id).shouldPreferRelayFirst(
                diagnosticClock.epochMillis(), network.generation, directFailureTtlMs,
            ),
        )
        val opId = if (network != null) currentDiagnosticOpId() else null
        if (route == 2) {
            diagnostics.record(
                level = DiagnosticLevel.DEBUG,
                stage = DiagnosticStage.CONNECTION,
                event = "router.cellular_skip_lan",
                opId = opId,
                deviceId = profile.id,
                fields = mapOf("targetHost" to profile.ip),
            )
        }
        // Only completed connector failures enter the Rust fallback policy.
        // Coroutine cancellation bypasses it and cannot trigger another dial.
        var direct: ProtocolException? = null
        var relay: ProtocolException? = null
        while (true) {
            val step = RustProtocol.nextRoute(
                route, direct != null, relay != null, relay is ProtocolException.RelayAuthFailed,
                network?.hasLanTransport == true, profile.autoSelect, direct?.errorKind?.triggersLanRediscovery == true,
            )
            when (step) {
                -1 -> throw checkNotNull(direct)
                -2 -> throw checkNotNull(relay)
                1 -> {
                    if (relay != null) diagnostics.record(
                        level = DiagnosticLevel.DEBUG,
                        stage = DiagnosticStage.CONNECTION,
                        event = "router.relay_first_fallback_direct",
                        opId = opId,
                        deviceId = profile.id,
                        errorKind = relay.errorKind,
                    )
                    try {
                        return openDirectWithTracking(profile, localDeviceName, timeouts.connectMs)
                    } catch (err: ProtocolException) {
                        direct = err
                    }
                }
                4 -> return openRelayWithTracking(
                    profile, localDeviceName, timeouts.relayConnectMs, RelayTunnelPurpose.EXPANSION,
                )
                2, 3 -> {
                    val session = try {
                        openRelayWithTracking(profile, localDeviceName, timeouts.relayConnectMs)
                    } catch (err: ProtocolException) {
                        relay = err
                        continue
                    }
                    if (direct != null) diagnostics.record(
                        level = DiagnosticLevel.INFO,
                        stage = DiagnosticStage.CONNECTION,
                        event = "router.direct_fallback_relay",
                        opId = opId,
                        deviceId = profile.id,
                        fields = mapOf("directErrorKind" to direct.errorKind.name),
                    )
                    if (step == 3) onDirectFallbackToRelay(profile)
                    return session
                }
                else -> error("Invalid transport route")
            }
        }
    }

    private suspend fun openDirectWithTracking(
        profile: DeviceProfile,
        localDeviceName: String,
        connectTimeoutMs: Int,
    ): OpenedSession {
        val endpoint = profile.directEndpointOrNull
            ?: throw ProtocolException.NetworkUnreachable(
                "Direct LAN address is not configured for ${profile.name}",
            )
        // A removed device must not be reinserted by a connection that finishes late.
        val state = runtimeRegistry.stateFor(profile.id)
        val result = openDirectSession(
            endpoint, profile.secretKeyHex, profile.tlsPolicy, localDeviceName, connectTimeoutMs,
        )
        val now = diagnosticClock.epochMillis()
        return when (result) {
            is NetworkResult.Success -> {
                state.recordDirectSuccess(now, result.networkGeneration)
                OpenedSession(result.value, ConnectionMode.DIRECT)
            }
            is NetworkResult.Failure -> {
                result.networkGeneration?.let { state.recordDirectFailure(result.error.errorKind, now, it) }
                throw result.error
            }
        }
    }

    private suspend fun openRelayWithTracking(
        profile: DeviceProfile,
        localDeviceName: String,
        timeoutMs: Int,
        purpose: RelayTunnelPurpose = RelayTunnelPurpose.REQUIRED,
    ): OpenedSession {
        val connector = relayConnector
            ?: throw ProtocolException.RelayDeviceOffline(
                "Relay transport is not available for ${profile.name}",
            )
        if (!profile.enableRelay || profile.relayEndpointOrNull == null) {
            throw ProtocolException.RelayDeviceOffline(
                "Relay transport is not enabled for ${profile.name}",
            )
        }
        val cipher = AesGcmCipher.fromHex(profile.secretKeyHex)
        val authGenerator = AuthHeaderGenerator(cipher = cipher, clock = wallClock)
        val state = runtimeRegistry.stateFor(profile.id)
        val result = connector.openRelayTunnel(profile, timeoutMs, purpose)
        val now = diagnosticClock.epochMillis()
        return when (result) {
            is NetworkResult.Success -> {
                val session = WindSendSession(result.value, localDeviceName, profile.ip, cipher, authGenerator, ioDispatcher)
                state.recordRelaySuccess(now, result.networkGeneration)
                OpenedSession(session, ConnectionMode.RELAY)
            }
            is NetworkResult.Failure -> {
                // A refused optional channel says nothing about the tunnel carrying the transfer.
                if (purpose == RelayTunnelPurpose.REQUIRED) {
                    result.networkGeneration?.let { state.recordRelayFailure(result.error.errorKind, now, it) }
                }
                throw result.error
            }
        }
    }

    companion object {
        private const val EXPAND_RELAY = -1
        private const val NEED_NETWORK = -1
        const val LARGE_TRANSFER_DIRECT_FIRST_BYTES: Long = 10L * 1024L * 1024L
    }
}
