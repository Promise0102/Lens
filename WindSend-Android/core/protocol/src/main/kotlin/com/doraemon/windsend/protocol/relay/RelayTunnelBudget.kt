package com.doraemon.windsend.protocol.relay

import com.doraemon.windsend.protocol.RustProtocol
import com.doraemon.windsend.protocol.transport.ConnectionDeadline
import java.net.SocketTimeoutException
import java.util.concurrent.TimeUnit

enum class RelayTunnelPurpose { REQUIRED, EXPANSION }

/** Only DEVICE_BUSY can open another attempt. The recovery limit starts before the first dial. */
internal class RelayTunnelBudget(
    timeoutMs: Int,
    private val nowNanos: () -> Long,
) {
    private val started = nowNanos()
    private val attemptNanos = TimeUnit.MILLISECONDS.toNanos(timeoutMs.toLong())
    private val recoveryNanos = RustProtocol.relayBudget(TOTAL, attemptNanos, 0L, 0L)
    val firstAttempt = ConnectionDeadline(started + attemptNanos, nowNanos)

    fun retryDelayMillis(purpose: RelayTunnelPurpose, retries: Int): Long? =
        RustProtocol.busyDelay(
            purpose == RelayTunnelPurpose.EXPANSION, retries, nowNanos() - started, recoveryNanos,
        ).takeIf { it > 0L }

    fun retryDeadline(): ConnectionDeadline = cappedDeadline(RETRY, nowNanos(), 0L)

    fun tlsDeadline(attempt: ConnectionDeadline): ConnectionDeadline {
        val now = nowNanos()
        return cappedDeadline(TLS, now, attempt.expiresAtNanos - now)
    }

    private fun cappedDeadline(mode: Int, now: Long, remaining: Long): ConnectionDeadline =
        when (val duration = RustProtocol.relayBudget(mode, attemptNanos, now - started, remaining)) {
            -1L -> throw SocketTimeoutException("Relay bridge deadline exceeded")
            -2L -> throw SocketTimeoutException("Relay recovery deadline exceeded")
            else -> ConnectionDeadline(now + duration, nowNanos)
        }

    private companion object {
        const val TOTAL = 0
        const val RETRY = 1
        const val TLS = 2
    }
}
