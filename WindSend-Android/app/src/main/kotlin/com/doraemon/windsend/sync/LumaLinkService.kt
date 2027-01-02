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
            .setContentTitle("Lens · $name")
            .setContentText(status).setContentIntent(open())
            .setOngoing(true).setOnlyAlertOnce(true).setSilent(true)
            .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
            .addAction(R.drawable.ic_sync, "停止互联", stop)
            .build()
    }

    // Re-check platform grants when doing work, including after channel or
    // permission changes in Settings. Never poll the clipboard for this.
    private fun permitted(): Boolean {
        if (canNotify(this)) return true
        owner?.endBackground()
        stopSelf()
        return false
    }

    private fun message(title: String, text: String) {
        scope.launch {
            if (owner?.background?.value != true || !permitted()) return@launch
            val redacted = NotificationCompat.Builder(this@LumaLinkService, ALERTS)
                .setSmallIcon(R.drawable.ic_sync_alt).setContentTitle("Lens").setContentText("收到一条电脑提醒").build()
            val card = NotificationCompat.Builder(this@LumaLinkService, ALERTS)
                .setSmallIcon(R.drawable.ic_sync_alt).setContentTitle(title.take(128))
                .setContentText(text.take(220)).setStyle(NotificationCompat.BigTextStyle().bigText(text.take(2400)))
                .setVisibility(NotificationCompat.VISIBILITY_PRIVATE).setPublicVersion(redacted)
                .setAutoCancel(true).setCategory(NotificationCompat.CATEGORY_STATUS)
                .setContentIntent(open()).build()
            runCatching { notifications.notify(9100 + counter.incrementAndGet() % 24, card) }
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val stop = intent?.action == STOP
        val id = intent?.getStringExtra(DEVICE)
        val active = id?.let { graph.clipboardSyncStore.visibleController(it) }
        when (DropProtocol.serviceAction(
            stop, owner != null, owner === active, active != null, active != null && canNotify(this),
        )) {
            DropProtocol.USER_STOP -> {
                owner?.toggleRunning(false)
                stopSelf()
                return START_NOT_STICKY
            }
            DropProtocol.KEEP -> return START_NOT_STICKY
            DropProtocol.START -> Unit
            else -> {
                stopSelf()
                return START_NOT_STICKY
            }
        }
        checkNotNull(id)
        checkNotNull(active)
        owner = active
        val lock = getSystemService(KeyguardManager::class.java)
        val started = runCatching {
            notifications.createNotificationChannel(NotificationChannel(LIVE,"后台互联",NotificationManager.IMPORTANCE_LOW))
            notifications.createNotificationChannel(NotificationChannel(ALERTS,"文件与电脑提醒",NotificationManager.IMPORTANCE_DEFAULT))
            if (notifications.getNotificationChannel(LIVE)?.importance == NotificationManager.IMPORTANCE_NONE) return@runCatching false
            ServiceCompat.startForeground(this, 9081, ongoing("正在连接电脑"),
                if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE else 0)
            active.beginBackground { lock != null && !lock.isDeviceLocked && permitted() }
        }.getOrDefault(false)
        if (!started) { stopSelf(); return START_NOT_STICKY }
        graph.islandInbox.background(id)
        scope.launch {
            active.background.collectLatest { if (!it) stopSelf() }
        }
        scope.launch {
            var previous = 0L
            active.uiState.map { it.phase }.distinctUntilChanged().collectLatest { phase ->
                if (!permitted()) return@collectLatest
                val wait = DropProtocol.recoveryMs(
                    active.background.value, phase == ClipboardSyncUiPhase.ACTIVE,
                    phase == ClipboardSyncUiPhase.CLOSED,
                    active.uiState.value.closeCode?.allowsFreshSessionRecovery == true, previous,
                )
                when {
                    wait == 0L -> previous = 0L
                    wait == DropProtocol.STOP_SYNC -> {
                        message("剪贴板同步已停止", "请打开连续剪贴板同步页面检查配对。")
                        active.toggleRunning(false)
                    }
                    wait > 0L -> {
                        delay(wait)
                        previous = wait
                        if (active.background.value && permitted()) active.reconnectNow()
                    }
                }
            }
        }

        scope.launch {
            combine(active.uiState.map { it.phase }.distinctUntilChanged(),active.islandConnected) { phase, ready ->
                if (!permitted()) return@combine null
                graph.islandInbox.background(id, ready)
                DropProtocol.status(phase == ClipboardSyncUiPhase.ACTIVE, ready).decodeToString()
            }.distinctUntilChanged().collectLatest { status -> if (status != null) runCatching { notifications.notify(9081,ongoing(status)) } }
        }
        val link = LumaDropReceiver(applicationContext,
            { graph.deviceRepository.findById(id) },
            { name -> DropProtocol.fileNotice(name.toByteArray())?.let { message("文件已收到", it.decodeToString()) } },
            { connected -> active.islandConnected.value = connected },
            ::message)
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
            context.getSystemService(NotificationManager::class.java)?.let {
                it.areNotificationsEnabled() && (Build.VERSION.SDK_INT < 26 ||
                    it.getNotificationChannel(LIVE)?.importance != NotificationManager.IMPORTANCE_NONE)
            } == true
        fun start(context: Context, deviceId: String): Boolean = runCatching {
            ContextCompat.startForegroundService(context, Intent(context, LumaLinkService::class.java).putExtra(DEVICE, deviceId))
        }.isSuccess
        fun stop(context: Context) { context.stopService(Intent(context,LumaLinkService::class.java)) }
    }
}
