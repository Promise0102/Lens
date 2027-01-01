package com.doraemon.windsend.platform

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class HomePickerRouteTest {
    @Test
    fun oldCallbackCannotConsumeNewSelectionEvenWhenItReturnsTheSameAddress() {
        val route = HomePickerRoute()
        val calls = mutableListOf<PickerCall>()
        route.launch(PickerContract.Document) { calls += it }
        assertEquals(PickerAction.Cancel, route.result(calls[0].id, false))
        route.launch(PickerContract.Document) { calls += it }
        val second = calls.last()
        val pending = HomePickerRoute(route.snapshot())
        assertEquals(second, pending.resume(true))
        assertFalse(calls[0].key == second.key)
        val delivered = mutableListOf<String>()
        fun callback(id: Int, uri: String) {
            if (pending.result(id, uri.isNotEmpty()) == PickerAction.Files) delivered.add(uri)
        }
        callback(calls[0].id, "content://fake/same")
        assertTrue(delivered.isEmpty())
        callback(second.id, "content://fake/same")
        callback(second.id, "content://fake/same")
        assertEquals(listOf("content://fake/same"), delivered)
        assertNull(pending.resume(true))
    }

    @Test
    fun everyFallbackHasItsOwnKeyAndMissingOwnerCannotUpload() {
        for ((primary, fallback) in listOf(
            PickerContract.Document to PickerContract.Content,
            PickerContract.Content to PickerContract.Document,
            PickerContract.Photos to PickerContract.MediaContent,
        )) {
            val route = HomePickerRoute()
            val calls = mutableListOf<PickerCall>()
            val outcome = route.launch(primary) {
                calls += it
                if (it.contract == primary) throw SecurityException("unavailable")
            }
            assertTrue((outcome as GuardedPickerAttemptOutcome.Launched).usedFallback)
            assertEquals(listOf(primary, fallback), calls.map { it.contract })
            assertFalse(calls.first().key == calls.last().key)
            assertEquals(PickerAction.Ignore, route.result(calls.first().id, true))
            val restored = HomePickerRoute(route.snapshot())
            assertNull(restored.resume(false))
            assertEquals(PickerAction.Ignore, restored.result(calls.last().id, true))
            assertEquals(PickerAction.Files, route.result(calls.last().id, true))
        }
    }

    @Test
    fun pinnedAppAndFolderRequestsNeverSwitchHandlers() {
        for (mode in listOf(PickerContract.Custom, PickerContract.Tree)) {
            val route = HomePickerRoute()
            val calls = mutableListOf<PickerCall>()
            val failed = route.launch(mode) {
                calls += it
                throw SecurityException("blocked")
            }
            assertFalse((failed as GuardedPickerAttemptOutcome.Failed).fallbackAttempted)
            assertEquals(1, calls.size)
            route.launch(PickerContract.Tree) { calls += it }
            assertEquals(PickerAction.Ignore, route.result(calls.first().id, true))
            assertEquals(PickerAction.Folder, route.result(calls.last().id, true))
        }
    }

    @Test
    fun busyRequestDoesNotRelabelTheOriginalTarget() {
        val route = HomePickerRoute()
        val calls = mutableListOf<PickerCall>()
        route.launch(PickerContract.Photos) { calls += it }
        val saved = route.snapshot()
        route.launch(PickerContract.Tree) { calls += it }
        assertEquals(1, calls.size)
        assertTrue(saved.contentEquals(route.snapshot()))
        assertEquals(PickerAction.Files, route.result(calls.single().id, true))
    }
}
