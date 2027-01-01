package com.doraemon.windsend.protocol.transport

import com.doraemon.windsend.protocol.RustProtocol
import java.net.SocketTimeoutException
import java.util.concurrent.TimeUnit

/** A fixed limit per blocking read. Socket APIs would interpret zero as an unlimited wait. */
@JvmInline
internal value class ReadTimeout(val millis: Int) {
    init {
        require(millis > 0)
    }
}

/** A monotonic cutoff shared by all stages that must finish within the same budget. */
class ConnectionDeadline internal constructor(
    internal val expiresAtNanos: Long,
    private val nowNanos: () -> Long,
) {
    fun remainingMillis(): Int = RustProtocol.remainingMillis(expiresAtNanos, nowNanos())

    internal fun requireMillis(message: String): Int = remainingMillis().also {
        if (it == 0) throw SocketTimeoutException(message)
    }

    internal fun snapshotReadTimeout(message: String): ReadTimeout = ReadTimeout(requireMillis(message))

    internal companion object {
        fun after(timeoutMs: Long, nowNanos: () -> Long = System::nanoTime): ConnectionDeadline {
            require(timeoutMs > 0)
            return ConnectionDeadline(nowNanos() + TimeUnit.MILLISECONDS.toNanos(timeoutMs), nowNanos)
        }
    }
}
