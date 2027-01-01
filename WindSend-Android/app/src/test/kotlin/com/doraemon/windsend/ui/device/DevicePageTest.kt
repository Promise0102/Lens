package com.doraemon.windsend.ui.device

import com.doraemon.windsend.protocol.device.DeviceProfile
import com.doraemon.windsend.ui.rust.RustUi
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DevicePageTest {
    private fun device(id: String) = DeviceProfile(id = id, name = id, ip = "192.0.2.1",
        secretKeyHex = "00".repeat(32), trustedCertificatePem = "test")
    private val peers = listOf(device("one"), device("two"), device("three"))
    private val ids = peers.map { it.id }

    @Test
    fun keyboardAndDragPreserveTheSelectedDeviceAcrossUpdates() {
        val moved = SortPage(peers, ids, true, 390, 1f, "two", "two", 0)
        assertEquals(listOf("two", "one", "three"), moved.order)
        assertEquals(0, moved.active)
        assertTrue(moved.moved)
        assertEquals(0, moved.actions(0))
        val after = SortPage(peers.reversed(), moved.order, true, 390, 1f)
        assertEquals(moved.order, after.order)
        assertEquals(2, after.actions(0))
        assertEquals(3, after.actions(1))
        assertEquals(1, after.actions(2))
        assertEquals(ids, SortPage(peers, after.order, false, 390, 1f, from = "two", target = 1).order)
    }

    @Test
    fun rejectedTargetsAndDeletedOwnersCannotMoveAnotherPeer() {
        val list = listOf(peers.first(), peers.last(), peers.last())
        val stale = SortPage(list, ids, false, 290, 2f, "two", "two", 1)
        assertEquals(listOf("one", "three"), stale.order)
        assertEquals(-1, stale.active)
        assertFalse(stale.moved)
        assertFalse(SortPage(peers, ids, false, 290, 2f, "one", "two", 2).moved)
        assertFalse(SortPage(peers, ids, false, 290, 2f, from = "one", target = -1).moved)
        assertEquals(1, stale.tree[7])
        assertEquals(0, SortPage(list, ids, true, 800, 1f).tree[7])
    }

    @Test
    fun onlyAParsedCertificateCanSubmitAndEditsRemoveAllMetadata() {
        fun scene(status: Int, submit: Int) = RustUi.page(64, intArrayOf(status, submit, 0, 0, 2, 1))
        fun roles(tree: IntArray) = tree.drop(10).chunked(5).map { it.first() }
        assertEquals(listOf(0), roles(scene(-1, 0)))
        assertEquals(listOf(1, 2), roles(scene(0, 0)))
        assertEquals(listOf(1, 2, 3), roles(scene(0, 1)))
        assertEquals(listOf(1, 2, 3), roles(scene(1, 1)))
        assertEquals(0, scene(1, 1)[6])
        assertEquals(0, scene(2, 0)[6])
        assertEquals(1, scene(2, 1)[6])
        assertTrue(9 in roles(scene(2, 0)))
        assertTrue(10 in roles(scene(2, 0)))
    }
}

internal data class VisibleDragSlot(
    val index: Int,
    val offsetPx: Int,
    val sizePx: Int,
) {
    fun shiftAfterSwapWith(neighbor: VisibleDragSlot): Int {
        val p = intArrayOf(index, offsetPx, sizePx, neighbor.index, neighbor.offsetPx, neighbor.sizePx)
        RustUi.place(7, 1f, p)
        return p[0]
    }
}

// Pass only the measured neighbours. Device identifiers remain on Android.
internal fun computeDragSwapTargetIndex(
    currentIndex: Int,
    dragOffsetYPx: Float,
    visibleSlots: List<VisibleDragSlot>,
    itemCount: Int,
): Int? {
    val slot = visibleSlots.firstOrNull { it.index == currentIndex } ?: return null
    val prev = visibleSlots.firstOrNull { it.index == currentIndex - 1 }
    val next = visibleSlots.firstOrNull { it.index == currentIndex + 1 }
    val p = intArrayOf(currentIndex, itemCount, slot.offsetPx, slot.sizePx,
        prev?.offsetPx ?: 0, prev?.sizePx ?: 0, next?.offsetPx ?: 0, next?.sizePx ?: 0)
    RustUi.place(6, dragOffsetYPx, p)
    return p[0].takeIf { it >= 0 }
}

/**
 * Preserves an in-progress user drag order when [latestDevices] emits property updates (such as
 * background LAN IP healing), while dropping removed IDs and appending newly added ones.
 */
internal fun reconcileOrderedDeviceIds(
    currentOrder: List<String>,
    latestDevices: List<DeviceProfile>,
): List<String> = SortPage(latestDevices, currentOrder, false, 0, 1f).order
