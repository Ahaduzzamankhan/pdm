package com.pdm.android.engine

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import com.pdm.android.MainActivity
import com.pdm.android.R

/**
 * Foreground service that keeps the Rust engine alive while downloads run.
 *
 * The engine itself (PdmEngineHolder) does the transfer; this service only
 * tells Android the process is doing user-visible work, so the OS does not
 * freeze or reclaim it when React Native is in the background. It shows one
 * persistent notification with live progress.
 */
class PdmDownloadService : Service() {

    private var inForeground = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        PdmEngineHolder.attach(this)
        createChannel(this)
        // The holder replays the current list immediately when a listener is
        // registered. Ignore that replay until onStartCommand has promoted
        // the service: stopping the service from onCreate before
        // startForeground() makes Android kill the app with
        // "did not then call Service.startForeground()".
        PdmEngineHolder.setListener(LISTENER) { tasks -> if (inForeground) update(tasks) }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val tasks = PdmEngineHolder.snapshotList()
        // Always promote first. startForegroundService() obliges the service to
        // call startForeground() within five seconds, even if there is no
        // active download anymore.
        try {
            startForegroundCompat(buildNotification(tasks))
            inForeground = true
        } catch (error: Exception) {
            // Background-start restrictions (Android 12+) can reject the
            // promotion; stop cleanly instead of crashing the process.
            inForeground = false
            stopSelf()
            return START_NOT_STICKY
        }
        if (!tasks.any { it.isActive() }) {
            inForeground = false
            stopForegroundCompat()
            stopSelf()
            return START_NOT_STICKY
        }
        return START_STICKY
    }

    private fun update(tasks: List<TaskRecord>) {
        if (!inForeground) return
        if (!tasks.any { it.isActive() }) {
            inForeground = false
            stopForegroundCompat()
            stopSelf()
            return
        }
        val notification = buildNotification(tasks)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
            ContextCompat.checkSelfPermission(this, android.Manifest.permission.POST_NOTIFICATIONS) !=
            android.content.pm.PackageManager.PERMISSION_GRANTED
        ) {
            // Without notification permission the system still runs the
            // foreground service; skip the update to avoid a SecurityException.
            return
        }
        val manager = getSystemService(NotificationManager::class.java) ?: return
        try {
            manager.notify(NOTIFICATION_ID, notification)
        } catch (_: SecurityException) {
            // Permission revoked while the download runs: keep transferring.
        }
    }

    override fun onDestroy() {
        inForeground = false
        PdmEngineHolder.clearListener(LISTENER)
        super.onDestroy()
    }

    private fun startForegroundCompat(notification: Notification) {
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
        } else {
            0
        }
        ServiceCompat.startForeground(this, NOTIFICATION_ID, notification, type)
    }

    private fun stopForegroundCompat() {
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
    }

    private fun buildNotification(tasks: List<TaskRecord>): Notification {
        val active = tasks.filter { it.isActive() }
        val speed = active.sumOf { it.speedBytesPerSec }
        val title = when (active.size) {
            0 -> "Download complete"
            1 -> active.first().fileName
            else -> "${active.size} downloads"
        }
        val bytes = active.sumOf { it.downloadedBytes }
        val total = active.sumOf { it.totalBytes }
        val text = when {
            active.isEmpty() -> "PDM finished the queue"
            speed > 0 -> "${formatBytes(bytes)} · ${formatBytes(speed)}/s"
            else -> formatBytes(bytes)
        }
        val builder = NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_launcher_foreground)
            .setContentTitle(title)
            .setContentText(text)
            .setOngoing(active.isNotEmpty())
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setCategory(NotificationCompat.CATEGORY_PROGRESS)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setContentIntent(openAppIntent(this))
        if (active.size == 1 && total > 0) {
            val task = active.first()
            val percent = (task.downloadedBytes * 100 / total).toInt().coerceIn(0, 100)
            builder.setProgress(100, percent, false)
        } else if (active.isNotEmpty()) {
            builder.setProgress(0, 0, true)
        }
        return builder.build()
    }

    companion object {
        private const val CHANNEL_ID = "pdm_downloads"
        private const val NOTIFICATION_ID = 4242
        private const val LISTENER = "foreground-service"

        /** Start (or wake) the foreground service when work is active. Safe to call often. */
        fun ensure(context: Context?) {
            val target = context ?: return
            // Only ask for a foreground slot when a transfer is really active;
            // a queued (Wi-Fi-only) task would otherwise start and stop the
            // service with nothing to show, which some Android versions treat
            // as a crash.
            if (!PdmEngineHolder.snapshotList().any { it.isActive() }) return
            val intent = Intent(target, PdmDownloadService::class.java)
            try {
                ContextCompat.startForegroundService(target, intent)
            } catch (_: Exception) {
                // Android 12+ can refuse a background foreground-service
                // start. The in-app transfer continues while the app is open.
            }
        }

        fun createChannel(context: Context) {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
            val manager = context.getSystemService(NotificationManager::class.java)
            if (manager.getNotificationChannel(CHANNEL_ID) != null) return
            val channel = NotificationChannel(
                CHANNEL_ID,
                "Downloads",
                NotificationManager.IMPORTANCE_LOW,
            ).apply {
                description = "Progress of running downloads"
                setShowBadge(false)
            }
            manager.createNotificationChannel(channel)
        }

        private fun openAppIntent(context: Context): PendingIntent {
            val intent = Intent(context, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            }
            return PendingIntent.getActivity(
                context,
                0,
                intent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
        }

        private fun formatBytes(value: Long): String {
            if (value <= 0) return "0 B"
            val units = arrayOf("B", "KB", "MB", "GB", "TB")
            var size = value.toDouble()
            var unit = 0
            while (size >= 1024 && unit < units.lastIndex) {
                size /= 1024
                unit++
            }
            return if (unit == 0) {
                "${size.toInt()} ${units[unit]}"
            } else {
                String.format(java.util.Locale.US, "%.1f %s", size, units[unit])
            }
        }
    }
}

fun TaskRecord.isActive(): Boolean = status == "downloading" || status == "connecting"
