package com.doraemon.windsend.sync

import android.Manifest
import android.app.*
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import com.doraemon.windsend.R
import com.doraemon.windsend.WindSendApplication
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.*
import java.util.concurrent.atomic.AtomicInteger

/** Explicit user opt-in. One owner, one WindSend connection, no boot receiver. */
internal class LumaLinkService : Service() {
    private val app get() = application as WindSendApplication
    private val graph get() = app.appGraph
    private val notifications by lazy { getSystemService(NotificationManager::class.java)!! }
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private var owner: ClipboardSyncController? = null
    private var receiver: LumaDropReceiver? = null
    private val counter = AtomicInteger()
    override fun onBind(intent: Intent?): IBinder? = null
    private fun open() = PendingIntent.getActivity(this, 179, app.openAppIntent(),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)

    private fun ongoing(status: String): Notification {
        val stop = PendingIntent.getService(this, 178,
            Intent(this, LumaLinkService::class.java).setAction(STOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        val name = owner?.uiState?.value?.deviceName.orEmpty().take(48)
        return NotificationCompat.Builder(this, LIVE)
            .setSmallIcon(R.drawable.ic_sync_alt)
            .setContentTitle("棱光互联 · $name")
            .setContentText(status).setContentIntent(open())
            .setOngoing(true).setOnlyAlertOnce(true).setSilent(true)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .addAction(R.drawable.ic_sync, "停止互联", stop)
            .build()
    }

    private fun message(title: String, text: String) {
        scope.launch {
            if (owner?.background?.value != true) return@launch
            val redacted = NotificationCompat.Builder(this@LumaLinkService, ALERTS)
                .setSmallIcon(R.drawable.ic_sync_alt).setContentTitle("棱光互联").setContentText("收到一条电脑提醒").build()
            val card = NotificationCompat.Builder(this@LumaLinkService, ALERTS)
                .setSmallIcon(R.drawable.ic_sync_alt).setContentTitle(title.take(128))
                .setContentText(text.take(220)).setStyle(NotificationCompat.BigTextStyle().bigText(text.take(2400)))
                .setVisibility(NotificationCompat.VISIBILITY_PRIVATE).setPublicVersion(redacted)
                .setAutoCancel(true).setCategory(NotificationCompat.CATEGORY_STATUS)
                .setContentIntent(open()).build()
            runCatching { notifications.notify(9100 + counter.incrementAndGet() % 24, card) }
        }
    }

    private fun notifyWork(kind: String, program: String, conversation: String, question: String, choices: List<String>) {
        val title = conversation.singleLine(96).ifBlank { "Codex 任务" }
        when (kind) {
            "progress" -> message("进度已完成", program.singleLine(72).ifBlank { "已选择的程序" })
            "done" -> message("已完成 · $title", "Codex 已完成本轮工作")
            "choice" -> message("待选择 · $title", buildString {
                append(question.singleLine(500).ifBlank { "请回电脑查看并选择" })
                choices.take(8).forEachIndexed { i, c -> append("\n").append(i+1).append(". ").append(c.singleLine(160)) }
            })
        }
    }
    private fun String.singleLine(max: Int) = replace(Regex("[\\p{Cc}\\p{Cf}\\s]+"), " ").trim().take(max)

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == STOP) {
            owner?.toggleRunning(false)
            stopSelf()
            return START_NOT_STICKY
        }
        val id = intent?.getStringExtra(DEVICE)
        val active = id?.let { graph.clipboardSyncStore.visibleController(it) }
        if (id == null || active == null || !canNotify(this)) {
            if (owner == null) stopSelf()
            return START_NOT_STICKY
        }
        if (owner === active) return START_NOT_STICKY
        if (owner != null) { stopSelf(); return START_NOT_STICKY }
        owner = active
        val lock = getSystemService(KeyguardManager::class.java)
        val started = runCatching {
            notifications.createNotificationChannel(NotificationChannel(LIVE,"后台互联",NotificationManager.IMPORTANCE_LOW))
            notifications.createNotificationChannel(NotificationChannel(ALERTS,"文件与电脑提醒",NotificationManager.IMPORTANCE_DEFAULT))
            if (notifications.getNotificationChannel(LIVE)?.importance == NotificationManager.IMPORTANCE_NONE) return@runCatching false
            ServiceCompat.startForeground(this, 9081, ongoing("正在连接电脑"),
                if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE else 0)
            active.beginBackground { lock != null && !lock.isDeviceLocked }
        }.getOrDefault(false)
        if (!started) { stopSelf(); return START_NOT_STICKY }
        graph.islandInbox.background(id)
        scope.launch {
            active.background.collectLatest { if (!it) stopSelf() }
        }
        scope.launch {
            var attempts = 0
            active.uiState.map { it.phase }.distinctUntilChanged().collectLatest { phase ->
                if (phase == ClipboardSyncUiPhase.ACTIVE) attempts = 0
                if (phase == ClipboardSyncUiPhase.CLOSED && active.background.value) {
                    if (active.uiState.value.closeCode?.allowsFreshSessionRecovery == true) {
                        delay(3000L shl attempts.coerceAtMost(4))
                        attempts = (attempts + 1).coerceAtMost(4)
                        if (active.background.value) active.reconnectNow()
                    } else {
                        message("剪贴板同步已停止", "请打开连续剪贴板同步页面检查配对。")
                        active.toggleRunning(false)
                    }
                }
            }
        }

        scope.launch {
            combine(active.uiState.map { it.phase }.distinctUntilChanged(),active.islandConnected) { phase, ready ->
                graph.islandInbox.background(id, ready)
                when {
                    phase == ClipboardSyncUiPhase.ACTIVE && ready -> "剪贴板已连接 · 可接收灵动岛文件和提醒"
                    phase == ClipboardSyncUiPhase.ACTIVE -> "剪贴板已连接 · 正在等待灵动岛"
                    ready -> "灵动岛已连接 · 正在等待剪贴板"
                    else -> "正在等待电脑连接"
                }
            }.distinctUntilChanged().collectLatest { status -> runCatching { notifications.notify(9081,ongoing(status)) } }
        }
        val link = LumaDropReceiver(applicationContext,
            { graph.deviceRepository.findById(id) },
            { name -> message("文件已收到", name.singleLine(160)) },
            { connected -> active.islandConnected.value = connected },
            ::notifyWork)
        receiver = link
        scope.launch(Dispatchers.IO) { link.run() }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        scope.cancel()
        receiver?.close()
        if (receiver != null) graph.islandInbox.background(null)
        receiver = null
        owner?.let { graph.clipboardSyncStore.releaseLink(it) }
        owner = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        super.onDestroy()
    }

    companion object {
        private const val DEVICE = "pairedDevice"
        private const val STOP = "cn.lumadesk.windsend.STOP_LINK"
        private const val LIVE = "lumadesk.live"
        private const val ALERTS = "lumadesk.alerts"
        fun canNotify(context: Context) = (Build.VERSION.SDK_INT < 33 ||
            ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED) &&
            context.getSystemService(NotificationManager::class.java)?.areNotificationsEnabled() == true
        fun start(context: Context, deviceId: String): Boolean = runCatching {
            ContextCompat.startForegroundService(context,Intent(context,LumaLinkService::class.java).putExtra(DEVICE, deviceId)) != null
        }.getOrDefault(false)
        fun stop(context: Context) { context.stopService(Intent(context,LumaLinkService::class.java)) }
    }
}
