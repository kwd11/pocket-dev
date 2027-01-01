package dz.kwadro.ferrodeck

import android.app.KeyguardManager
import android.content.Context
import android.graphics.PixelFormat
import android.hardware.display.DisplayManager
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.ContextThemeWrapper
import android.view.Display
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.WindowManager
import android.view.WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
import android.view.WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY

/** The approval sheet on top of other apps, so a request can be read and answered without leaving them. */
object Over {
    private val main = Handler(Looper.getMainLooper())
    private var sheet: Sheet? = null
    private var id = 0

    /** Not over the lock screen: the sheet would be waiting under the finger that unlocks the phone. */
    fun canShow(context: Context) = !Native.onScreen && Settings.canDrawOverlays(context) &&
        !context.getSystemService(KeyguardManager::class.java).isKeyguardLocked

    /** Shows the oldest request, if none is up. */
    fun next(app: Context) { main.post { show(app) } }

    /** Takes the sheet away without answering. */
    fun hide(which: Int? = null) { main.post { if (which == null || which == id) remove() } }

    private fun show(app: Context) {
        if (sheet != null || !canShow(app)) return
        val (first, request, count) = synchronized(Native.pending) {
            val e = Native.pending.entries.firstOrNull() ?: return
            Triple(e.key, e.value, Native.pending.size)
        }
        val display = app.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY)
        val context = ContextThemeWrapper(app.createDisplayContext(display).createWindowContext(TYPE_APPLICATION_OVERLAY, null), R.style.Ferrodeck)
        // Touching outside only puts it away: here that touch was probably meant for the other app. The notification stays.
        val next = approval(context, request.title, request.detail, count, request.ends, cancel = ::remove) { yes ->
            remove()
            Asking.answer(app, first, yes)
            show(app)
        }
        // Not focusable: typing and the back button keep going to the app underneath.
        val how = WindowManager.LayoutParams(MATCH_PARENT, MATCH_PARENT, TYPE_APPLICATION_OVERLAY, FLAG_NOT_FOCUSABLE, PixelFormat.TRANSLUCENT)
        // The permission can be taken back at any moment.
        runCatching { context.getSystemService(WindowManager::class.java).addView(next, how) }.onSuccess { sheet = next; id = first }
    }

    private fun remove() {
        sheet?.let { it.context.getSystemService(WindowManager::class.java).removeView(it) }
        sheet = null
        id = 0
    }
}
