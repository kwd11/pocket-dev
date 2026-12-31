package dz.kwadro.ferrodeck

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent

/** Tells Android that terminals are running, so it does not stop them in the background. */
class KeepAlive : Service() {
    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        getSystemService(NotificationManager::class.java)
            .createNotificationChannel(NotificationChannel("run", "Running terminals", NotificationManager.IMPORTANCE_LOW))
        val open = PendingIntent.getActivity(this, 0, Intent(this, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        startForeground(1, Notification.Builder(this, "run")
            .setSmallIcon(R.drawable.mark)
            .setContentTitle("Terminals are running")
            .setContentIntent(open)
            .build())
        return START_NOT_STICKY
    }
}
