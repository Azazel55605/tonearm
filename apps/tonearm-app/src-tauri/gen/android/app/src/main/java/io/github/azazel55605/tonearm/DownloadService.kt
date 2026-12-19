package io.github.azazel55605.tonearm

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat

/** The Rust worker owns the queue. Hold foreground status only while it is
 * transferring, independently of the activity, media session and audio focus. */
class DownloadService : Service() {
    companion object {
        private const val CHANNEL = "downloads"
        private const val NOTIFICATION = 2
        private val main = Handler(Looper.getMainLooper())
        private var workers = 0
        private var starting = false
        private var service: DownloadService? = null
        @Volatile var allowed = true
            private set

        fun worker(context: Context, active: Boolean) {
            main.post {
                workers = (workers + if (active) 1 else -1).coerceAtLeast(0)
                update(context)
            }
        }

        fun foreground(context: Context) {
            allowed = true
            update(context)
        }

        private fun update(context: Context) {
            if (workers == 0) {
                // A pending foreground start must promote itself before stopping.
                service?.finish()
            } else if (allowed && service == null && !starting) {
                starting = true
                try {
                    ContextCompat.startForegroundService(context, Intent(context, DownloadService::class.java))
                } catch (e: RuntimeException) {
                    starting = false
                    allowed = false
                    android.util.Log.w("Tonearm", "Waiting for the app to resume downloads", e)
                }
            }
        }
    }

    private var wake: PowerManager.WakeLock? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        starting = false
        service = this
        if (Build.VERSION.SDK_INT >= 26) {
            getSystemService(NotificationManager::class.java).createNotificationChannel(
                NotificationChannel(CHANNEL, "Downloads", NotificationManager.IMPORTANCE_LOW)
            )
        }
        val notice = NotificationCompat.Builder(this, CHANNEL)
            .setContentTitle("Downloading music")
            .setContentText("Open Tonearm to see progress or pause downloads")
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentIntent(PlaybackService.openApp(this))
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setProgress(0, 0, true)
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .build()
        try {
            startForeground(NOTIFICATION, notice)
            if (workers > 0 && allowed) {
                if (wake == null) {
                    wake = getSystemService(PowerManager::class.java)
                        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Tonearm:downloads")
                        .apply { acquire(6 * 60 * 60 * 1000L) }
                }
            } else finish()
        } catch (e: RuntimeException) {
            allowed = false
            android.util.Log.w("Tonearm", "Android refused the download service", e)
            finish()
        }
        return START_NOT_STICKY
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        allowed = false
        finish()
    }

    private fun finish() {
        if (service === this) service = null
        release()
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun release() {
        wake?.let { if (it.isHeld) it.release() }
        wake = null
    }

    override fun onDestroy() {
        if (service === this) {
            service = null
            allowed = false
        }
        release()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null
}
