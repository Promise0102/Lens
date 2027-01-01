package com.doraemon.windsend.ui.rust

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.Velocity
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.compose.ui.platform.LocalView
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

// UI-thread bridge. Rust supplies anchors, drag consumption, Back destinations
// and velocity thresholds. Android owns the nested input stream and frame job.
private class SheetHost(
    private val scope: CoroutineScope,
    private val partial: Boolean,
    var density: Int,
    private val dismiss: () -> Unit,
) : NestedScrollConnection {
    private var height by mutableIntStateOf(0)
    val dim get() = RustUi.motion(34, offset, height.toFloat(), 0f)
    private var viewport = 0
    private var job: Job? = null
    fun dispose() { job?.cancel() }
    private var dragging = false
    var offset by mutableFloatStateOf(0f)
        private set
    var target by mutableIntStateOf(0)
        private set
    var canCollapse by mutableStateOf(false)
        private set
    var measured by mutableStateOf(false)
        private set

    private fun plan(event: Int, sample: Float = 0f, from: Float = offset): IntArray {
        val p = intArrayOf(height, viewport, partial.bit(), target, from.toBits(), event, density, 0, 0)
        RustUi.place(19, sample, p)
        return p
    }

    fun resize(sheet: Int = height, available: Int = viewport) {
        height = sheet
        viewport = available
        if (height <= 0 || viewport <= 0) return
        settle(if (measured) 8 else 0)
        measured = true
    }

    private fun settle(event: Int, velocity: Float = 0f) {
        if (height <= 0 || viewport <= 0) return
        job?.cancel()
        dragging = false
        val p = plan(event, velocity)
        target = p[0]
        offset = Float.fromBits(p[1])
        val end = Float.fromBits(p[2])
        canCollapse = p[3] != 0
        job = scope.launch {
            playRustMotion(offset, end, 18) { offset = it }
            if (target == 2) dismiss()
        }
    }

    fun close() = settle(3)
    fun back() = settle(4)
    fun expand() = settle(5)
    fun collapse() = settle(6)
    fun cancelBack() = settle(8)
    fun previewBack(start: Float, fraction: Float) {
        if (!measured) return
        job?.cancel()
        offset = Float.fromBits(plan(7, fraction, start)[1])
    }

    fun drag(delta: Float): Float {
        if (!measured || target == 2) return 0f
        val p = plan(1, delta)
        val consumed = Float.fromBits(p[4])
        if (consumed != 0f) {
            job?.cancel()
            dragging = true
            offset = Float.fromBits(p[1])
        }
        return consumed
    }

    fun release(speed: Float) {
        if (dragging) settle(2, speed)
    }

    private fun owns(event: Int, sample: Float, source: NestedScrollSource? = null): Boolean {
        val p = intArrayOf(event, (source == NestedScrollSource.UserInput).bit(), dragging.bit(), offset.toBits())
        RustUi.place(26, sample, p)
        return p[0] == 1
    }

    override fun onPreScroll(available: Offset, source: NestedScrollSource) =
        if (owns(0, available.y, source)) Offset(0f, drag(available.y)) else Offset.Zero

    override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource) =
        if (owns(1, available.y, source)) Offset(0f, drag(available.y)) else Offset.Zero

    override suspend fun onPreFling(available: Velocity): Velocity {
        if (!owns(2, available.y)) return Velocity.Zero
        release(available.y)
        return Velocity(0f, available.y)
    }

    override suspend fun onPostFling(consumed: Velocity, available: Velocity): Velocity {
        if (!owns(3, available.y)) return Velocity.Zero
        release(available.y)
        return Velocity(0f, available.y)
    }
}

@Composable
internal fun RustModalBottomSheet(
    onDismissRequest: () -> Unit,
    skipPartiallyExpanded: Boolean = false,
    content: @Composable RustStackScope.() -> Unit,
) {
    val metrics = sheetMetrics(compact = false)
    val dismissed by rememberUpdatedState(onDismissRequest)
    val scope = rememberCoroutineScope()
    val density = (LocalDensity.current.density * 1000).toInt()
    val host = remember(skipPartiallyExpanded) {
        SheetHost(scope, !skipPartiallyExpanded, density) { dismissed() }
    }
    SideEffect { host.density = density }
    DisposableEffect(host) { onDispose { host.dispose() } }
    Dialog(
        onDismissRequest = host::back,
        properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false),
    ) {
        val window = (LocalView.current.parent as? DialogWindowProvider)?.window
        DisposableEffect(window) {
            window?.setDimAmount(0f)
            onDispose {}
        }
        PredictiveBackHandler(enabled = host.measured && host.target != 2) { events ->
            val start = host.offset
            try {
                events.collect { host.previewBack(start, it.progress) }
                host.back()
            } catch (cancelled: CancellationException) {
                host.cancelBack()
                throw cancelled
            }
        }
        val pane = stringResource(androidx.compose.material3.R.string.m3c_bottom_sheet_pane_title)
        val handle = stringResource(androidx.compose.material3.R.string.m3c_bottom_sheet_drag_handle_description)
        val close = stringResource(androidx.compose.ui.R.string.close_sheet)
        val radius = metrics[1].dp
        val colors = MaterialTheme.colorScheme
        RustBox(Modifier.fillMaxSize()) {
            RustBox(Modifier.fillMaxSize().graphicsLayer {
                alpha = if (host.measured) host.dim else 0f
            }.rustChrome(Chrome.Page, fill = colors.scrim)
                .clickable(interactionSource = null, indication = null, onClickLabel = close, onClick = host::close)
                .semantics { contentDescription = close })
            RustBox(Modifier.fillMaxSize().imePadding()
                .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))
                .onSizeChanged { host.resize(available = it.height) }, contentAlignment = Alignment.BottomCenter) {
                RustSurface(
                    Modifier.widthIn(max = metrics[0].dp).fillMaxWidth().onSizeChanged { host.resize(sheet = it.height) }
                        .graphicsLayer {
                            translationY = host.offset
                            alpha = if (host.measured) 1f else 0f
                        }
                        .inactiveDuringExit(host.target != 2)
                        .nestedScroll(host)
                        .draggable(rememberDraggableState { host.drag(it) }, Orientation.Vertical,
                            onDragStopped = { host.release(it) })
                        .semantics { paneTitle = pane },
                    shape = RoundedCornerShape(topStart = radius, topEnd = radius),
                    color = colors.surfaceContainerLow,
                ) {
                    RustColumn(Modifier.fillMaxWidth().navigationBarsPadding()) {
                        RustBox(Modifier.fillMaxWidth().clickable {
                            if (host.target == 1) host.expand() else host.collapse()
                        }.semantics(mergeDescendants = true) {
                            contentDescription = handle
                            dismiss { host.close(); true }
                            if (host.target == 1) expand { host.expand(); true }
                            else if (host.canCollapse) collapse { host.collapse(); true }
                        }) {
                            RustSheetHandle(metrics[2].dp, colors.onSurfaceVariant)
                        }
                        content()
                    }
                }
            }
        }
    }
}
