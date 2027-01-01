package com.doraemon.windsend.sync

import com.doraemon.windsend.protocol.device.DeviceProfile

// Also runs directly on the JVM without Android, JUnit or a network.
internal object IslandTargetChecks {
    private fun assertNull(value: Any?) = check(value == null)
    private fun assertEquals(expected: Any?, value: Any?) = check(expected == value)
    private fun assertTrue(value: Boolean) = check(value)
    private fun assertFalse(value: Boolean) = check(!value)

    @JvmStatic fun main(args: Array<String>) {
        automaticConnectionRequiresVisibleMainAndExactlyOnePeer()
        transportChangesRequireFreshAuthentication()
        noPublicDnsLoopbackOrRelayTraffic()
        println("PASS: visible lifecycle, one or several pairings, explicit selection, retry and file-only credentials.")
    }

    private val a = DeviceProfile("one", "paired", "192.168.88.10", secretKeyHex = "ad".repeat(32), trustedCertificatePem = "fixture")
    private val b = a.copy(id = "two", ip = "10.88.23.32")

    fun automaticConnectionRequiresVisibleMainAndExactlyOnePeer() {
        val selector = IslandTarget()
        assertNull(selector.find(emptyList(), true, false))
        assertEquals(a, selector.find(listOf(a), true, false))
        assertNull(selector.find(listOf(a), false, false))
        assertNull(selector.find(listOf(a), true, true))
        assertNull(selector.find(listOf(a, b), true, false))
        selector.choose(b.id)
        assertEquals(b, selector.find(listOf(a, b), true, false))
        assertNull(selector.find(listOf(a, b), true, true))
        assertNull(selector.find(listOf(a, b), false, false))
        assertEquals(b, selector.find(listOf(b, a), true, false))
        assertNull(selector.find(listOf(a), true, false))
        assertEquals(a, selector.find(listOf(a), true, false))
        selector.choose(b.id)
        assertNull(selector.find(emptyList(), false, false))
        assertEquals(b, selector.find(listOf(a, b), true, false))
        selector.choose(null)
        assertNull(selector.find(listOf(b), true, false))
        selector.choose(a.id)
        assertEquals(a, selector.find(listOf(a), true, false))
    }

    fun transportChangesRequireFreshAuthentication() {
        assertTrue(a.matchesDrop(a.copy(unfolded = !a.unfolded)))
        assertFalse(a.matchesDrop(null))
        assertFalse(a.matchesDrop(a.copy(ip = b.ip)))
        assertFalse(a.matchesDrop(a.copy(secretKeyHex = "cd".repeat(32))))
        assertFalse(a.matchesDrop(a.copy(trustedCertificatePem = "replacement")))
        assertFalse(a.matchesDrop(a.copy(onlyUseRelay = true)))
        assertFalse(a.matchesDrop(a.copy(id = "replaced")))
        assertEquals(8_000L, DropProtocol.nextRetry(true, 16_000L))
        assertEquals(20_000L, DropProtocol.nextRetry(false, 16_000L))
    }

    fun noPublicDnsLoopbackOrRelayTraffic() {
        for (ip in listOf("127.0.0.1", "localhost", "172.32.3.4", "::1", "100.128.1.1", "10.00.0.1", "10.0.0.256", "1.1.1.1"))
            assertFalse(a.copy(ip = ip).canReceiveIslandFiles())
        for (ip in listOf("192.168.1.2", "100.64.19.2", "10.57.1.4", "172.16.10.4"))
            assertTrue(a.copy(ip = ip).canReceiveIslandFiles())
        assertFalse(a.copy(onlyUseRelay = true).canReceiveIslandFiles())
        assertFalse(a.copy(trustedCertificatePem = "").canReceiveIslandFiles())
        assertFalse(a.copy(secretKeyHex = "broken").canReceiveIslandFiles())
    }
}
