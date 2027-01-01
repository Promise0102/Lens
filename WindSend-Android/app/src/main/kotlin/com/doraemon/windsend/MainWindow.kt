package com.doraemon.windsend

import android.graphics.Color
import android.content.res.Resources
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.addCallback
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.platform.ViewCompositionStrategy
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.lifecycleScope
import androidx.lifecycle.repeatOnLifecycle
import com.doraemon.windsend.data.DeviceStoreState
import com.doraemon.windsend.diagnostics.CrashDiagnosticHandler
import com.doraemon.windsend.diagnostics.CrashMarker
import com.doraemon.windsend.diagnostics.DiagnosticEvent
import com.doraemon.windsend.diagnostics.DiagnosticLevel
import com.doraemon.windsend.diagnostics.DiagnosticStage
import com.doraemon.windsend.feedback.AppCompletion
import com.doraemon.windsend.platform.ProvideAppLocale
import com.doraemon.windsend.runtime.AppGraph
import com.doraemon.windsend.runtime.AppUiSettings
import com.doraemon.windsend.runtime.HomeCards
import com.doraemon.windsend.runtime.StartupMetrics
import com.doraemon.windsend.sync.ClipboardSyncController
import com.doraemon.windsend.transfer.ActiveTransferState
import com.doraemon.windsend.ui.backup.BackupSession
import com.doraemon.windsend.ui.device.windowDrafts
import com.doraemon.windsend.ui.feedback.ActionFeedback
import com.doraemon.windsend.ui.home.HomeFilePickers
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.bit
import com.doraemon.windsend.ui.theme.WindSendTheme
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.merge
import kotlinx.coroutines.launch

/** One immutable update for all visible and outgoing screens. No controller
 * is acquired, released or restored by a page being animated out. */
internal data class WindowFrame(
    val route: AppRoute,
    val plan: IntArray,
    val settings: AppUiSettings,
    val startup: StartupMetrics,
    val store: DeviceStoreState,
    val transfers: Map<String, ActiveTransferState>,
    val pending: List<AppCompletion>,
    val crash: CrashMarker?,
    val backup: BackupSession?,
    val sync: ClipboardSyncController?,
)

internal class MainWindow(
    private val activity: ComponentActivity,
    private val graph: AppGraph,
    private val sessions: MainWindowState,
    private val route: () -> AppRoute,
    private val navigate: (AppRoute) -> Unit,
    private val cards: (HomeCards) -> Unit,
) {
    private val synchronization = SyncNavigation(activity, graph)
    private val filePickers = HomeFilePickers(activity, graph, sessions.results::postFeedback)
    private val drafts = activity.windowDrafts(sessions.detachedDrafts) { deviceId, count ->
        graph.diagnostics.record(
            level = DiagnosticLevel.DEBUG, stage = DiagnosticStage.UI,
            event = "ui.text_composer.draft_memory_only", deviceId = deviceId,
            fields = mapOf("characterCount" to count.toString()),
        )
    }
    private val back = activity.onBackPressedDispatcher.addCallback(activity, enabled = false) {
        navigate(route().parent())
    }
    private var frame by mutableStateOf<WindowFrame?>(null)
    private var input = intArrayOf()
    private var dark: Boolean? = null

    fun focusChanged(focused: Boolean) = synchronization.focusChanged(focused)

    /** Called synchronously for navigation, otherwise coalesced by the window
     * lifecycle. Do not re-plan routes for transfer progress or theme changes. */
    fun update() {
        val current = route()
        val store = graph.deviceStoreState.value
        val peers = (store as? DeviceStoreState.Ready)?.devices.orEmpty()
        val sync = current as? AppRoute.ClipboardSync
        val pending = graph.completions.pendingForegroundEvents.value
        val crash = graph.pendingCrashNotice.value
        val startup = graph.startupMetrics.value
        val state = intArrayOf(current.stack(), (crash != null).bit(), pending.size,
            (activity.lifecycle.currentState == Lifecycle.State.RESUMED).bit(),
            when (store) {
                DeviceStoreState.Loading -> -1
                DeviceStoreState.Failed -> -2
                is DeviceStoreState.Ready -> peers.size
            },
            (sync != null && peers.any { it.id == sync.deviceId }).bit(), (startup.firstFrameMillis != null).bit())
        val plan = if (state.contentEquals(input)) checkNotNull(frame).plan
            else RustUi.page(62, state).also { input = state }
        back.isEnabled = plan[1] != 0
        frame = WindowFrame(
            current, plan, graph.settings.value, startup, store, graph.activeTransfers.value,
            pending, crash, sessions.bindBackup(plan[9], plan[0]),
            synchronization.bind(sync?.deviceId?.takeIf { plan[8] != 0 }),
        )
    }

    private fun committed(shown: WindowFrame, resources: Resources, darkTheme: Boolean) {
        if (shown !== frame || shown.route !== route()) return
        cards(HomeCards.entries[shown.plan[7]])
        synchronization.commit(shown.sync)
        if (dark != darkTheme) {
            dark = darkTheme
            val bar = if (darkTheme) SystemBarStyle.dark(Color.TRANSPARENT)
                else SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
            activity.enableEdgeToEdge(statusBarStyle = bar, navigationBarStyle = bar)
        }
        if (shown.plan[4] != 0 && activity.lifecycle.currentState == Lifecycle.State.RESUMED &&
            shown.pending === graph.completions.pendingForegroundEvents.value) {
            sessions.results.showCompletions(graph.completions.drain(), shown.settings.saveDirectories)
        }
        if (shown.plan[3] != 0 && shown.crash === graph.pendingCrashNotice.value) {
            if (shown.plan[3] == 2) sessions.results.postFeedback(ActionFeedback(
                id = 0L, message = resources.getString(R.string.diagnostics_previous_crash_notice),
                isError = true, diagnosticOpId = CrashDiagnosticHandler.EVENT_UNCAUGHT_EXCEPTION,
            ))
            graph.acknowledgeCrashNotice()
        }
    }

    fun install(
        requestPermission: () -> Unit,
        notificationSettings: () -> Unit,
        export: suspend () -> Result<Unit>,
        exportFiltered: suspend (List<DiagnosticEvent>, String, Map<String, String>) -> Result<Unit>,
    ) {
        update()
        activity.lifecycleScope.launch {
            activity.repeatOnLifecycle(Lifecycle.State.STARTED) {
                merge(graph.settings, graph.startupMetrics, graph.deviceStoreState, graph.activeTransfers,
                    graph.pendingCrashNotice, graph.completions.pendingForegroundEvents,
                    activity.lifecycle.currentStateFlow).conflate().collect { update() }
            }
        }
        // Remaining Compose screens share this single platform host. They are
        // visual consumers, not owners of permission, picker, or route state.
        val pages = ComposeView(activity)
        pages.setViewCompositionStrategy(ViewCompositionStrategy.DisposeOnViewTreeLifecycleDestroyed)
        pages.setContent {
            val current = checkNotNull(frame)
            val settings = current.settings
            ProvideAppLocale(settings.appLanguage) {
                WindSendTheme(settings.themePreference, settings.colorSeed, settings.useDynamicColor) { effectiveDark ->
                    val resources = LocalResources.current
                    SideEffect { committed(current, resources, effectiveDark) }
                    MainAppContent(
                        sessions = sessions,
                        filePickers = filePickers,
                        composerDrafts = drafts,
                        activityContext = activity,
                        graph = graph,
                        frame = current,
                        onRouteChange = { next -> if (current.route === route()) navigate(next) },
                        effectiveDark = effectiveDark,
                        onRequestNotificationPermission = requestPermission,
                        onOpenNotificationSettings = notificationSettings,
                        onExportDiagnostics = export,
                        onExportFilteredDiagnostics = exportFiltered,
                    )
                }
            }
        }
        activity.setContentView(pages)
    }
}
