package com.doraemon.windsend.sync

import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch

// Cancelling the IO coroutine alone cannot interrupt a blocking TLS read.
// Arm the closer before touching a socket, on a dispatcher independent of IO.
internal suspend fun withDropCancellation(close: () -> Unit, run: suspend () -> Unit) = coroutineScope {
    val closer = launch(Dispatchers.Default, start = CoroutineStart.UNDISPATCHED) {
        try {
            awaitCancellation()
        } finally {
            close()
        }
    }
    try {
        run()
    } finally {
        closer.cancel()
    }
}

/** JNI boundary. Byte arrays carry UTF-8 on the wire, including non-BMP names. */
internal object DropProtocol {
    init { System.loadLibrary("lumalink_android") }

    const val DROPPED_TARGET = -2
    const val STOP = -1
    const val KEEP = 0
    const val START = 1
    const val USER_STOP = 2
    const val STOP_SYNC = -1L

    external fun pairedAddress(ip: ByteArray, relayOnly: Boolean, hasCertificate: Boolean, key: ByteArray): ByteArray?
    external fun target(
        visible: Boolean, service: Boolean, paused: Boolean, count: Int, explicit: Boolean, index: Int,
    ): Int
    external fun serviceAction(
        stop: Boolean, owner: Boolean, sameOwner: Boolean, visible: Boolean, notifications: Boolean,
    ): Int
    external fun recoveryMs(
        running: Boolean, active: Boolean, closed: Boolean, recoverable: Boolean, previous: Long,
    ): Long
    external fun clipboardAccess(
        sameVisit: Boolean, disposed: Boolean, paused: Boolean, visible: Boolean,
        focused: Boolean, background: Boolean, unlocked: Boolean,
    ): Boolean
    external fun receive(
        filesOnly: Boolean, keyHex: ByteArray, install: ByteArray, model: ByteArray, io: DropIo,
    )
    external fun status(clipboard: Boolean, island: Boolean): ByteArray
    external fun fileNotice(name: ByteArray): ByteArray?
    external fun nextRetry(filesOnly: Boolean, currentMs: Long): Long
}

/** Synchronous calls owned by one authenticated socket on the IO dispatcher. */
internal interface DropIo {
    fun active()
    fun read(buffer: ByteArray, offset: Int, count: Int): Int
    fun send(packet: ByteArray)
    fun connected()
    fun notice(payload: ByteArray)
    fun begin(metadata: ByteArray)
    fun write(buffer: ByteArray, count: Int)
    fun sync()
    fun publish(candidate: ByteArray): Boolean
    fun received()
    fun finish(abort: Boolean, disconnect: Boolean)
}
