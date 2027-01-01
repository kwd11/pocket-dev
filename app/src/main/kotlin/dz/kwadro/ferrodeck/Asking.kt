package dz.kwadro.ferrodeck

import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.os.Build
import android.os.SystemClock
import java.security.SecureRandom

/** Requests that arrive while another app is on screen, answered from the notification. */
object Asking {
    private const val CHANNEL = "ask"
    /** No sound or pop-up of its own: the sheet over the other app is already there. */
    private const val QUIET = "ask-quiet"
    /** Programs in a terminal run as this app and could send it messages, so a yes must carry this. */
    private val secret = ByteArray(24).also { SecureRandom().nextBytes(it) }.joinToString("") { "%02x".format(it) }

    /** Short, plain and not known to do damage. Anything else is read on the full screen first. */
    private fun quick(r: Native.Request, words: String) =
        words.length <= 200 && words == r.detail && r.detail.none { it in "\\`$\n" } && ("root" !in r.title || harm(r.detail) == null)

    fun show(context: Context, id: Int, r: Native.Request) {
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(CHANNEL, "Requests to approve", NotificationManager.IMPORTANCE_HIGH))
        manager.createNotificationChannel(NotificationChannel(QUIET, "Requests shown over other apps", NotificationManager.IMPORTANCE_LOW))
        val channel = if (Over.canShow(context)) QUIET else CHANNEL
        val open = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
        val words = visible(r.detail)
        fun reply(yes: Boolean) = PendingIntent.getBroadcast(context, id * 2 + if (yes) 1 else 0,
            Intent(context, Answer::class.java).putExtra("id", id).putExtra("yes", yes).putExtra("secret", secret),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        fun action(name: String, intent: PendingIntent, unlock: Boolean) =
            Notification.Action.Builder(null as Icon?, name, intent).apply { if (Build.VERSION.SDK_INT >= 31) setAuthenticationRequired(unlock) }.build()
        val (yes, no) = when {
            "root" in r.title -> "Run once" to "Don't run"
            r.title.startsWith("Let") -> "Allow" to "No"
            else -> "Install" to "No"
        }
        val hidden = Notification.Builder(context, CHANNEL).setSmallIcon(R.drawable.mark).setContentTitle("A program is waiting for your answer").build()
        val harm = if ("root" in r.title) harm(r.detail) else null
        manager.notify("ask", id, Notification.Builder(context, channel)
            .setSmallIcon(R.drawable.mark)
            .setColor(if (harm != null) Ink.alarm else Ink.sun)
            .setContentTitle(r.title)
            .setContentText(words)
            .setStyle(Notification.BigTextStyle().bigText(if (harm != null) "$harm\n$words" else words))
            .setContentIntent(open)
            .setCategory(Notification.CATEGORY_CALL)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setPublicVersion(hidden)
            .setTimeoutAfter((r.ends - System.currentTimeMillis()).coerceAtLeast(1))
            .addAction(action(no, reply(false), false))
            .addAction(if (quick(r, words)) action(yes, reply(true), true) else action("Review", open, true))
            .build())
    }

    fun hide(context: Context, id: Int) = context.getSystemService(NotificationManager::class.java).cancel("ask", id)

    fun answer(context: Context, id: Int, yes: Boolean) {
        hide(context, id)
        synchronized(Native.pending) { Native.pending.remove(id) } ?: return
        Native.answer(id, yes)
        Native.host?.dismiss(id)
    }

    class Answer : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.getStringExtra("secret") != secret) return
            val id = intent.getIntExtra("id", -1)
            val yes = intent.getBooleanExtra("yes", false)
            val request = synchronized(Native.pending) { Native.pending[id] }
            if (yes && request != null) {
                if (context.getSystemService(KeyguardManager::class.java).isDeviceLocked) return
                // It may pop up under a finger that was tapping something else.
                if (SystemClock.elapsedRealtime() - request.asked < 700) return
            }
            Over.hide(id)
            answer(context, id, yes)
        }
    }
}
