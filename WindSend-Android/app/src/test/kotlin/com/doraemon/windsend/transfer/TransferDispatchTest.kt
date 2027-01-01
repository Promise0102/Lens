package com.doraemon.windsend.transfer

import com.doraemon.windsend.protocol.RustProtocol
import com.doraemon.windsend.runtime.RustRuntime
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class TransferDispatchTest {
    @Test
    fun sequentialUploadsAndEmptyDownloadsStayOnTheirOwnPaths() {
        val sizes = longArrayOf(0, 20, 1, 0, 21)
        assertArrayEquals(intArrayOf(3, -2, 3, -5, 1, 4), RustProtocol.batch(sizes, 3, 10, true))
        sizes[4] = -1L
        assertArrayEquals(intArrayOf(5, 1, -2, 3, 4, 5), RustProtocol.batch(sizes, 3, 10, false))
        assertArrayEquals(intArrayOf(1, 1), RustProtocol.batch(longArrayOf(Long.MAX_VALUE), 2, Long.MAX_VALUE, true))
    }

    @Test
    fun cancelSelectionKeepsExactIdentityAndSkipsStaleSession() {
        val ids = arrayOf("📂\u0000", "\uD800", "\uFFFD", "📂")
        val targets = arrayOf("📂", "missing", "\uD800", "📂")
        assertArrayEquals(intArrayOf(3, 1), RustRuntime.cancelPlan(ids, targets, false, true))
        assertArrayEquals(intArrayOf(), RustRuntime.cancelPlan(ids, targets, false, false))
        val devices = arrayOf("台式机", "手机", "台式机")
        assertArrayEquals(intArrayOf(0, 2), RustRuntime.cancelPlan(devices, arrayOf("台式机"), true, true))
    }

    @Test
    fun onlyFreshGrantBearingStartsRequestRedelivery() {
        for (flags in 0..7) {
            val session = flags and 1 != 0
            val redelivery = flags and 2 != 0
            val grants = flags and 4 != 0
            val expected = when {
                !session || redelivery -> 0
                grants -> 2
                else -> 1
            }
            assertEquals(expected, RustRuntime.serviceStart(session, redelivery, grants))
        }
    }

    @Test
    fun acceptanceClosesTheRestartWindowAndCompletionIsIdempotent() {
        val state = LongArray(1)
        assertEquals(1, RustRuntime.transfer(state, 0, 1, 1))
        assertEquals(1, RustRuntime.transfer(state, 1, 10, 10))
        assertEquals(1, RustRuntime.transfer(state, 3, 0, 0))
        assertEquals(1, RustRuntime.transfer(state, 2, 0, 0))
        assertEquals(0, RustRuntime.transfer(state, 3, 0, 0))
        assertEquals(1, RustRuntime.transfer(state, 4, 0, 0))
        assertEquals(0, RustRuntime.transfer(state, 4, 0, 0))
    }
}
