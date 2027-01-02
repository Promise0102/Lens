package com.doraemon.windsend

import com.doraemon.windsend.ui.home.LensCommand
import com.doraemon.windsend.ui.home.tabIndex
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class LensNavigationTest {
    @Test fun tabsFollowTheirVisualOrderIndependentlyOfStackDepth() {
        val pages = listOf(AppRoute.Home, AppRoute.Home.openHistory(), AppRoute.Settings)
        assertEquals(listOf(0, 1, 2), pages.map { it.primaryTab(false)?.tabIndex })
        assertEquals(LensCommand.History, AppRoute.Settings.openHistory("file").primaryTab(false))
    }

    @Test fun embeddedWorkflowsKeepTheirBackDestination() {
        for (base in listOf(AppRoute.ClipboardSync("test"), AppRoute.Backup(), AppRoute.DeviceSettings("test"))) {
            val history = base.openHistory("file")
            assertNull(history.primaryTab(false))
            assertEquals(base, history.parent())
        }
        assertNull(AppRoute.Home.primaryTab(true))
        assertNull(AppRoute.Settings.openDiagnostics().primaryTab(false))
    }

    @Test fun consumingAFileRequestDoesNotReselectOrRecreateTheTab() {
        val incoming = AppRoute.Settings.openHistory("incoming")
        val consumed = incoming.copy(incomingOpId = null)
        assertEquals(incoming.primaryTab(false), consumed.primaryTab(false))
        assertEquals(incoming.stateKey(), consumed.stateKey())
        assertEquals(AppRoute.Settings, consumed.parent())
    }
}
