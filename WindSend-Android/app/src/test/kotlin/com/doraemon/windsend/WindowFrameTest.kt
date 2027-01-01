package com.doraemon.windsend

import com.doraemon.windsend.runtime.HomeCards
import com.doraemon.windsend.ui.rust.RustUi
import org.junit.Assert.assertEquals
import org.junit.Test

class WindowFrameTest {
    private fun plan(route: AppRoute, count: Int = 1, match: Int = 1, resumed: Int = 1) =
        RustUi.page(62, intArrayOf(route.stack(), 1, 1, resumed, count, match, 1))

    @Test
    fun visibleDeviceCardsFollowTheHydratedStoreOnlyOnHome() {
        fun cards(route: AppRoute, count: Int) = HomeCards.entries[plan(route, count)[7]]
        assertEquals(HomeCards.LOADING, cards(AppRoute.Home, -1))
        assertEquals(HomeCards.AVAILABLE, cards(AppRoute.Home, 2))
        assertEquals(HomeCards.NOT_APPLICABLE, cards(AppRoute.Home, 0))
        assertEquals(HomeCards.NOT_APPLICABLE, cards(AppRoute.Home.openDiagnostics(), 2))
    }

    @Test
    fun coveredBackupStaysAliveUntilItsWorkingPageCloses() {
        for (parent in listOf(AppRoute.Settings, AppRoute.Home)) {
            val backup = AppRoute.Backup(parent)
            val covered = backup.openHistory().openDiagnostics()
            assertEquals(1, plan(covered)[0])
            assertEquals(1, plan(covered.parent())[0])
            assertEquals(2, plan(covered.parent().parent())[0])
            assertEquals(backup.stack(), plan(covered)[9])
            assertEquals(backup.stack(), plan(backup)[9])
            assertEquals(0, plan(backup.parent())[9])
            assertEquals(0, plan(backup.parent())[0])
            assertEquals(0, plan(covered)[2])
            assertEquals(1, plan(covered)[3])
        }
    }

    @Test
    fun backgroundDoesNotDrainFeedbackAndOverlaysNeverAcquireClipboard() {
        val route = AppRoute.ClipboardSync("peer")
        val history = route.openHistory()
        assertEquals(0, plan(route, resumed = 0)[4])
        assertEquals(1, plan(route)[4])
        assertEquals(1, plan(route)[8])
        assertEquals(0, plan(history)[8])
        assertEquals(0, plan(history.parent(), match = 0)[8])
        assertEquals(0, plan(history.parent(), count = 0)[8])
        assertEquals(1, plan(history.parent())[8])
    }
}
