package com.doraemon.windsend.ui.sync

import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.Prompt
import com.doraemon.windsend.ui.rust.ShowPrompt
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.RustPanel
import com.doraemon.windsend.sync.ClipboardSyncUiState
import android.Manifest
import android.os.Build
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.doraemon.windsend.sync.ClipboardSyncController
import com.doraemon.windsend.sync.LumaLinkService

@Composable
internal fun LumaLinkToggle(
    controller: ClipboardSyncController,
    state: ClipboardSyncUiState,
    current: Boolean,
    surface: SyncSurface,
    active: Boolean,
    pending: () -> LinkConsent?,
    onPending: (LinkConsent?) -> Unit,
    onNotificationAccess: (Boolean) -> Unit,
) {
    val context = LocalContext.current
    val id = state.deviceId
    val visible by rememberUpdatedState(current)
    var ask by remember(controller, state.sessionId, current) { mutableStateOf<LinkConsent?>(null) }
    fun decision(event: Int, granted: Boolean = false): Int {
        val needsNotification = Build.VERSION.SDK_INT >= 33 && !LumaLinkService.canNotify(context)
        return RustUi.command(event, (if (controller.uiState.value.isRunning) 1 else 0) or
            (if (controller.background.value) 2 else 0) or
            (if (needsNotification) 4 else 0) or (if (granted) 8 else 0))
    }
    fun declined() = Toast.makeText(context, "未开启后台互联。", Toast.LENGTH_SHORT).show()
    fun valid(request: LinkConsent) = request.valid(controller.uiState.value, visible, controller.background.value)
    fun launchLink(request: LinkConsent) {
        if (!valid(request)) return
        val allowed = LumaLinkService.canNotify(context)
        onNotificationAccess(allowed)
        if (!allowed || !LumaLinkService.start(context, id)) {
            Toast.makeText(context, "请允许通知后再开启后台互联。", Toast.LENGTH_LONG).show()
        }
    }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        val request = pending()
        onPending(null)
        onNotificationAccess(LumaLinkService.canNotify(context))
        if (request != null && valid(request)) {
            when (decision(2, granted)) {
                4 -> launchLink(request)
                5 -> declined()
            }
        }
    }
    fun toggle() {
        if (!visible || !surface.changeLink || state.sessionId != controller.uiState.value.sessionId) return
        when (decision(0)) {
            1 -> ask = LinkConsent(state)
            2 -> controller.endBackground()
        }
    }
    val subtitle = when (surface.link) {
        3 -> "通知权限已关闭，后台互联已暂停"
        2 -> "灵动岛已连接 · 可接收文件和提醒"
        1 -> "等待电脑连接 · 剪贴板受系统授权限制"
        else -> "保持连接，接收剪贴板、文件与电脑提醒"
    }
    RustPanel("toggle", "后台互联", subtitle,
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
        open = active, connected = surface.link == 2,
        actions = listOf(UiAction("main", enabled = surface.changeLink, tap = ::toggle)))
    val request = ask
    if (request != null && valid(request)) {
        val close = { ask = null }
        ShowPrompt(Prompt(close, "开启后台互联？", "仅连接已选的配对电脑。解锁时，系统允许读取的剪贴板变化会自动同步，可能包括私人内容。标记为敏感的手机剪贴板会跳过。部分手机需要返回此页或用快捷按钮发送。\n\n电脑可向本机发送文件。启用电脑提醒后，通知可包含对话名称、问题与选项。可随时在常驻通知中停止。",
            owner = id, actions = listOf(
                UiAction("plain", "取消", tap = close),
                UiAction("filled", "允许并开启") {
                    if (ask === request && valid(request)) {
                        ask = null
                        when (decision(1)) {
                            3 -> {
                                onPending(request)
                                permission.launch(Manifest.permission.POST_NOTIFICATIONS)
                            }
                            4 -> launchLink(request)
                            5 -> declined()
                        }
                    }
                },
            )))
    }
}
