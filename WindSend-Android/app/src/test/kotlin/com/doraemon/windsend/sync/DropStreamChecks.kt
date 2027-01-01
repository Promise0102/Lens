package com.doraemon.windsend.sync

import java.io.ByteArrayInputStream
import java.net.SocketException
import java.nio.ByteBuffer
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout

/** A synthetic blocked stream, no real device, server, filesystem or network. */
internal object DropStreamChecks {
    @JvmStatic fun main(args: Array<String>) {
        blockedReadCancelsSession()
        println("PASS: cancelling a blocked JNI read closes the stream, aborts the partial file and disconnects once")
    }

    fun blockedReadCancelsSession() = runBlocking {
        val stream = BlockedFile()
        val receiver = launch(Dispatchers.IO) {
            withDropCancellation(stream::close) {
                try {
                    DropProtocol.receive(true, "ad".repeat(32).toByteArray(), ByteArray(32), byteArrayOf(), stream)
                    error("Expected a cancelled read")
                } catch (_: SocketException) {
                    check(stream.stopped.count == 0L)
                }
            }
        }
        check(stream.reading.await(5, TimeUnit.SECONDS))
        withTimeout(3_000) { receiver.cancelAndJoin() }
        check(stream.completions == 1 && stream.opens == 1 && stream.closed == 1)
    }

    private class BlockedFile : DropIo {
        // Challenge, authenticated, file, one-byte name, one pending payload byte.
        private val data = ByteArrayInputStream(ByteBuffer.allocate(45).apply {
            put(ByteArray(32))
            put(1)
            put(1)
            putShort(1)
            put('f'.code.toByte())
            putLong(1)
        }.array())
        val reading = CountDownLatch(1)
        val stopped = CountDownLatch(1)
        var opens = 0
        var completions = 0
        var closed = 0

        override fun active() = Unit
        override fun connected() { opens++ }
        override fun read(buffer: ByteArray, offset: Int, count: Int): Int {
            val n = data.read(buffer, offset, count)
            if (n > 0) return n
            reading.countDown()
            check(stopped.await(10, TimeUnit.SECONDS))
            throw SocketException("Synthetic close")
        }
        override fun send(packet: ByteArray) { check(packet.size > 1) }
        override fun begin(metadata: ByteArray) = Unit
        override fun write(buffer: ByteArray, count: Int) = error("No bytes available")
        override fun sync() = error("Unexpected flush")
        override fun publish(candidate: ByteArray) = error("Unexpected publish")
        override fun received() = error("Unexpected notification")
        override fun notice(payload: ByteArray) = error("Unexpected notice")
        override fun finish(abort: Boolean, disconnect: Boolean) {
            check(abort && disconnect)
            completions++
        }
        fun close() {
            closed++
            stopped.countDown()
        }
    }
}
