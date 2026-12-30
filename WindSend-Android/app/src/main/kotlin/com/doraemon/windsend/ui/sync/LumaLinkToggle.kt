package com.doraemon.windsend.ui.sync
import android.Manifest
import android.os.Build
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.*
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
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
    fun launchLink() {
        if (!LumaLinkService.canNotify(context) || !LumaLinkService.start(context,id))
            Toast.makeText(context,"请允许通知后再开启后台互联。",Toast.LENGTH_LONG).show()
    }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {
        if (it && running) launchLink() else Toast.makeText(context,"未开启后台互联。",Toast.LENGTH_SHORT).show()
    }
    val container by animateColorAsState(
        if (active) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.surfaceContainer,
        tween(180), label = "Link surface")
    Surface(modifier = Modifier.fillMaxWidth().padding(horizontal=16.dp,vertical=4.dp),
        color=container, shape=RoundedCornerShape(20.dp)) {
        Row(modifier=Modifier.padding(horizontal=16.dp,vertical=6.dp), verticalAlignment=Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text("后台互联",style=MaterialTheme.typography.titleSmall)
                AnimatedContent(targetState=when {
                    active && drop -> "灵动岛已连接 · 可接收文件和提醒"
                    active -> "等待电脑连接 · 剪贴板受系统授权限制"
                    else -> "保持连接，接收剪贴板、文件与电脑提醒"
                },transitionSpec={ fadeIn(tween(160)) togetherWith fadeOut(tween(100)) },label="Link state") {
                    Text(it,style=MaterialTheme.typography.bodySmall)
                }
            }
            Spacer(Modifier.width(10.dp))
            Switch(checked=active, enabled=running||active, onCheckedChange={
                if(it) ask=true else LumaLinkService.stop(context)
            })
        }
    }
    if(ask) AlertDialog(
        onDismissRequest={ask=false}, title={Text("开启后台互联？")},
        text={Text("仅连接已选的配对电脑。解锁时，系统允许读取的剪贴板变化会自动同步，可能包括私人内容。标记为敏感的手机剪贴板会跳过。部分手机需要返回此页或用快捷按钮发送。\n\n电脑可向本机发送文件。启用电脑提醒后，通知可包含对话名称、问题与选项。可随时在常驻通知中停止。")},
        confirmButton={TextButton(onClick={
            ask=false
            if(Build.VERSION.SDK_INT>=33&&!LumaLinkService.canNotify(context))
                permission.launch(Manifest.permission.POST_NOTIFICATIONS)
            else launchLink()
        }){Text("允许并开启")}},
        dismissButton={TextButton(onClick={ask=false}){Text("取消")}}
    )
}
