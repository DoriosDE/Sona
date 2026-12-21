package de.sona.ime

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder

/**
 * Keeps Sona running while the browser shows the ChatGPT sign-in.
 * Without it Android freezes the app in the background and blocks its network. The browser's
 * redirect to localhost:1455 then never gets an answer and the page loads endlessly.
 * A short service: Android ends it after about three minutes at the latest.
 */
class SignInService : Service() {
    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(
            NotificationChannel(CHANNEL, "Anmeldung", NotificationManager.IMPORTANCE_LOW)
                .apply { setShowBadge(false) })
        val notification = Notification.Builder(this, CHANNEL)
            .setSmallIcon(applicationInfo.icon)
            .setContentTitle("Sona wartet auf ChatGPT")
            .setContentText("Anmeldung im Browser abschließen und zu Sona zurückkehren.")
            .setOngoing(true)
            .build()
        try {
            if (Build.VERSION.SDK_INT >= 34)
                startForeground(ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_SHORT_SERVICE)
            else startForeground(ID, notification)
        } catch (_: RuntimeException) {
            stopSelf()
        }
        return START_NOT_STICKY
    }

    /** Android 14+: the time limit of a short service is up. */
    override fun onTimeout(startId: Int) {
        stopSelf()
    }

    companion object {
        private const val CHANNEL = "sign-in"
        private const val ID = 7

        /** Main thread, while Sona is in the foreground. False if Android refused. */
        fun start(c: Context): Boolean = try {
            c.startForegroundService(Intent(c, SignInService::class.java)) != null
        } catch (_: RuntimeException) {
            false
        }

        fun stop(c: Context) {
            c.stopService(Intent(c, SignInService::class.java))
        }
    }
}
