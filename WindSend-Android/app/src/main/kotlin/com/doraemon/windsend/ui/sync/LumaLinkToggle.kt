package com.doraemon.windsend.ui.sync

import com.doraemon.windsend.ui.rust.UiAction
import com.doraemon.windsend.ui.rust.Prompt
import com.doraemon.windsend.ui.rust.ShowPrompt
import com.doraemon.windsend.ui.rust.RustUi
import com.doraemon.windsend.ui.rust.RustPanel
import androidx.compose.runtime.saveable.rememberSaveable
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
internal fun LumaLinkToggle(controller: ClipboardSyncController, id: String, running: Boolean) {
    val context = LocalContext.current
    val active by controller.background.collectAsState()
    val drop by controller.islandConnected.collectAsState()
    var ask by remember(id) { mutableStateOf(false) }
    var pending by rememberSaveable(id) { mutableStateOf<String?>(null) }
    fun decision(event: Int, granted: Boolean = false): Int {
        val needsNotification = Build.VERSION.SDK_INT >= 33 && !LumaLinkService.canNotify(context)
        return RustUi.command(event, (if (running) 1 else 0) or (if (active) 2 else 0) or
            (if (needsNotification) 4 else 0) or (if (granted) 8 else 0))
    }
    fun declined() = Toast.makeText(context, "未开启后台互联。", Toast.LENGTH_SHORT).show()
    fun launchLink() {
        if (!LumaLinkService.canNotify(context) || !LumaLinkService.start(context,id))
            Toast.makeText(context,"请允许通知后再开启后台互联。",Toast.LENGTH_LONG).show()
    }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        val requested = pending == id
        pending = null
        when (decision(2, requested && it)) {
            4 -> launchLink()
            5 -> declined()
        }
    }
    fun toggle() {
        when (decision(0)) {
            1 -> ask = true
            2 -> LumaLinkService.stop(context)
        }
    }
    val state = when {
        active && drop -> "灵动岛已连接 · 可接收文件和提醒"
        active -> "等待电脑连接 · 剪贴板受系统授权限制"
        else -> "保持连接，接收剪贴板、文件与电脑提醒"
    }
    RustPanel("toggle", "后台互联", state,
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
        open = active, connected = active && drop,
        actions = listOf(UiAction("main", enabled = running || active, tap = ::toggle)))
    if (ask) {
        val close = { ask = false }
        ShowPrompt(Prompt(close, "开启后台互联？", "仅连接已选的配对电脑。解锁时，系统允许读取的剪贴板变化会自动同步，可能包括私人内容。标记为敏感的手机剪贴板会跳过。部分手机需要返回此页或用快捷按钮发送。\n\n电脑可向本机发送文件。启用电脑提醒后，通知可包含对话名称、问题与选项。可随时在常驻通知中停止。",
            owner = id, actions = listOf(
                UiAction("plain", "取消", tap = close),
                UiAction("filled", "允许并开启") {
                    if (ask) {
                        ask = false
                        when (decision(1)) {
                            3 -> {
                                pending = id
                                permission.launch(Manifest.permission.POST_NOTIFICATIONS)
                            }
                            4 -> launchLink()
                            5 -> declined()
                        }
                    }
                },
            )))
    }
}
