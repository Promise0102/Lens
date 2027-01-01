package com.doraemon.windsend.ui.home

import com.doraemon.windsend.ui.rust.Body
import com.doraemon.windsend.ui.rust.DeviceButton
import com.doraemon.windsend.ui.rust.HomeCommand
import com.doraemon.windsend.ui.rust.HomeTree
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class HomeSceneTest {
    @Test
    fun queuedAndLiveRowsStayWithTheOriginalPeerAfterSortOrRemoval() {
        val queue = listOf("alpha", "beta", "gone", "alpha", "beta")
        val order = TransferSlots(listOf("beta", "other", "alpha"), queue)
        assertEquals(listOf(1, 4), order[0].toList())
        assertTrue(order[1].isEmpty())
        assertEquals(listOf(0, 3), order[2].toList())
        assertEquals(listOf(0, 3), TransferSlots(listOf("alpha"), queue)[0].toList())
    }

    @Test
    fun reusedLabelsAndIdsCannotInheritPendingActionsForADifferentPeer() {
        val a = com.doraemon.windsend.protocol.device.DeviceProfile(
            id = "a", name = "same", ip = "192.0.2.1", secretKeyHex = "", trustedCertificatePem = "")
        val b = a.copy(id = "b")
        val owners = PeerOwners()
        owners.update(listOf(a, b))
        val token = owners.token("a")
        assertFalse(owners.current("b", token))
        owners.update(listOf(b, a.copy(unfolded = false)))
        assertTrue(owners.current("a", token))
        owners.update(listOf(a.copy(ip = "192.0.2.2")))
        assertFalse(owners.current("a", token))
        val replacement = owners.token("a")
        owners.update(emptyList())
        owners.update(listOf(a.copy(ip = "192.0.2.2")))
        assertFalse(owners.current("a", replacement))
    }

    private fun page(
        count: Int = 0,
        peers: List<Int> = emptyList(),
        canvas: Boolean = true,
        feedback: Boolean = false,
        palette: Boolean = false,
        sdk: Int = 31,
        pending: Int = 0,
        dynamic: Boolean = false,
    ) = HomeTree(count, pending, 360, 1f, feedback, palette, canvas, sdk, 18, 2, dynamic, peers)

    @Test
    fun loadFailureAndEmptyStateNeverShareRecoveryActions() {
        val loading = page(-1)
        assertEquals(Body.Loading, loading.body)
        assertTrue(loading.stateActions.isEmpty())
        val failed = page(-2)
        assertEquals(Body.Failed, failed.body)
        assertEquals(listOf(HomeCommand.Retry, HomeCommand.Restore, HomeCommand.Diagnostics), failed.stateActions)
        assertEquals(Body.Empty, page().body)
        assertEquals(listOf(HomeCommand.Add, HomeCommand.Restore), page().stateActions)
    }

    @Test
    fun feedbackPreservesOpenPaletteAndAccessibleModeUsesOnlyVisibleAnchors() {
        val normal = page()
        assertTrue(normal.drawHeader)
        assertTrue(HomeCommand.History in normal.header)
        assertFalse(HomeCommand.Sort in normal.menu)
        assertFalse(HomeCommand.Copies in normal.menu)
        val feedback = page(feedback = true)
        assertFalse(feedback.drawHeader)
        assertEquals(listOf(HomeCommand.More), feedback.header)
        val accessible = page(canvas = false, feedback = true, palette = true)
        assertFalse(accessible.drawHeader)
        assertEquals(listOf(HomeCommand.Brightness, HomeCommand.Palette, HomeCommand.More), accessible.header)
        assertEquals(listOf(2 to true), accessible.colors.filter { it.second })
        assertEquals(listOf(-1 to true), page(dynamic = true).colors.filter { it.second })
        assertFalse(page(sdk = 30).colors.any { it.first < 0 })
    }

    @Test
    fun listReorderMovesCapabilitiesAndBusyStateWithThePeer() {
        val desktop = 4 or 8 or 16 or 32 or 128 or 256
        val busy = 1 or 4
        val a = page(2, listOf(desktop, busy), pending = 2)
        assertEquals(Body.Content, a.body)
        assertTrue(HomeCommand.Sort in a.menu)
        assertTrue(HomeCommand.Copies in a.menu)
        assertTrue(DeviceButton.Retry to true in a.rows[0].buttons)
        assertTrue(DeviceButton.Files to true in a.rows[0].buttons)
        assertTrue(DeviceButton.Copy to false in a.rows[1].buttons)
        assertEquals(140L, a.rows[1].busyDelay)
        val b = page(2, listOf(busy or 1024, desktop or 2))
        assertEquals(0L, b.rows[0].busyDelay)
        assertFalse(b.rows[0].transfer)
        assertTrue(DeviceButton.Files to false in b.rows[1].buttons)
        assertTrue(DeviceButton.Copy to true in b.rows[1].buttons)
    }
}
