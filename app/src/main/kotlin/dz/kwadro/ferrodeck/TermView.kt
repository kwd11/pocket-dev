package dz.kwadro.ferrodeck

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.opengl.GLSurfaceView
import android.text.InputType
import android.view.GestureDetector
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputMethodManager
import android.widget.OverScroller
import android.widget.Toast
import javax.microedition.khronos.egl.EGLConfig
import javax.microedition.khronos.opengles.GL10

class TermView(context: Context, private val keys: KeyRow) : GLSurfaceView(context), GLSurfaceView.Renderer {
    private val prefs = context.getSharedPreferences("app", Context.MODE_PRIVATE)
    private val density = resources.displayMetrics.density
    private var size = prefs.getFloat("text", 13f)
    private val fling = OverScroller(context)
    private var flingY = 0
    private var selecting = false

    private val scale = ScaleGestureDetector(context, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
        override fun onScale(d: ScaleGestureDetector): Boolean {
            val wanted = (size * d.scaleFactor).coerceIn(7f, 30f)
            // Whole steps only, because each new size redraws every letter.
            if (kotlin.math.abs(wanted - size) < 0.5f) return false
            size = wanted
            prefs.edit().putFloat("text", size).apply()
            queueEvent { Native.textSize(size * density) }
            return true
        }
    })

    private val touch = GestureDetector(context, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent): Boolean { fling.forceFinished(true); return true }
        override fun onSingleTapUp(e: MotionEvent): Boolean { showKeyboard(); return true }
        override fun onScroll(a: MotionEvent?, b: MotionEvent, dx: Float, dy: Float): Boolean {
            if (!scale.isInProgress) Native.scroll(-dy, b.x, b.y)
            return true
        }
        override fun onFling(a: MotionEvent?, b: MotionEvent, vx: Float, vy: Float): Boolean {
            flingY = 0
            fling.fling(0, 0, 0, vy.toInt(), 0, 0, Int.MIN_VALUE, Int.MAX_VALUE)
            step(b.x, b.y)
            return true
        }
        override fun onLongPress(e: MotionEvent) {
            if (scale.isInProgress) return
            selecting = true
            performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            Native.select(e.x, e.y, true)
        }
    })

    init {
        setEGLContextClientVersion(3)
        setEGLConfigChooser(8, 8, 8, 0, 0, 0)
        preserveEGLContextOnPause = true
        setRenderer(this)
        renderMode = RENDERMODE_WHEN_DIRTY
        isFocusableInTouchMode = true
        contentDescription = "Terminal"
    }

    /** One scroll step per screen refresh, so a fling follows the display's own rate. */
    private fun step(x: Float, y: Float) {
        if (!fling.computeScrollOffset()) return
        val more = Native.scroll((fling.currY - flingY).toFloat(), x, y)
        flingY = fling.currY
        if (more) postOnAnimation { step(x, y) } else fling.forceFinished(true)
    }

    fun showKeyboard() {
        requestFocus()
        context.getSystemService(InputMethodManager::class.java).showSoftInput(this, 0)
    }

    override fun onTouchEvent(e: MotionEvent): Boolean {
        scale.onTouchEvent(e)
        if (selecting) {
            if (e.actionMasked == MotionEvent.ACTION_MOVE) Native.select(e.x, e.y, false)
            if (e.actionMasked == MotionEvent.ACTION_UP || e.actionMasked == MotionEvent.ACTION_CANCEL) {
                selecting = false
                Native.takeSelection()?.let { copy(it); Toast.makeText(context, "Copied", Toast.LENGTH_SHORT).show() }
            }
        }
        return touch.onTouchEvent(e) || true
    }

    fun copy(text: String) =
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("Terminal", text))

    fun paste() {
        val clip = context.getSystemService(ClipboardManager::class.java).primaryClip ?: return
        if (clip.itemCount > 0) Native.paste(clip.getItemAt(0).coerceToText(context).toString())
    }

    override fun onSurfaceCreated(gl: GL10?, config: EGLConfig?) {
        val error = Native.surfaceCreated(size * density)
        if (error.isNotEmpty()) post { Toast.makeText(context, "The GPU could not start: $error", Toast.LENGTH_LONG).show() }
    }
    override fun onSurfaceChanged(gl: GL10?, w: Int, h: Int) = Native.surfaceChanged(w, h)
    override fun onDrawFrame(gl: GL10?) = Native.draw()

    override fun onKeyDown(code: Int, e: KeyEvent): Boolean {
        if (code == KeyEvent.KEYCODE_BACK || e.isSystem) return super.onKeyDown(code, e)
        val (ctrl, alt) = keys.take()
        if (Native.key(code, ctrl || e.isCtrlPressed, alt || e.isAltPressed, e.isShiftPressed)) return true
        val c = e.getUnicodeChar(e.metaState and (KeyEvent.META_CTRL_MASK or KeyEvent.META_ALT_LEFT_ON or KeyEvent.META_ALT_ON).inv())
        if (c == 0 || c and android.view.KeyCharacterMap.COMBINING_ACCENT != 0) return super.onKeyDown(code, e)
        Native.type(String(Character.toChars(c)), ctrl || e.isCtrlPressed, alt || e.isAltPressed)
        return true
    }

    override fun onCheckIsTextEditor() = true

    override fun onCreateInputConnection(info: EditorInfo): BaseInputConnection {
        // Not a "visible password" field: keyboards hide their voice button on those.
        info.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
        info.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_ACTION_NONE
        return Input()
    }

    /** Voice typing keeps revising its text, so each revision replaces only the part that changed. */
    private inner class Input : BaseInputConnection(this@TermView, false) {
        private var shown = ""

        private fun replace(next: String) {
            val same = shown.commonPrefixWith(next)
            val gone = shown.substring(same.length)
            repeat(gone.codePointCount(0, gone.length)) { Native.key(KeyEvent.KEYCODE_DEL, false, false, false) }
            val added = next.substring(same.length)
            if (added.isNotEmpty()) {
                val (ctrl, alt) = keys.take()
                Native.type(added, ctrl, alt)
            }
            shown = next
        }
        override fun setComposingText(text: CharSequence, cursor: Int): Boolean { replace(text.toString()); return true }
        override fun commitText(text: CharSequence, cursor: Int): Boolean { replace(text.toString()); shown = ""; return true }
        override fun finishComposingText(): Boolean { shown = ""; return true }
        override fun deleteSurroundingText(before: Int, after: Int): Boolean {
            repeat(before) { Native.key(KeyEvent.KEYCODE_DEL, false, false, false) }
            repeat(after) { Native.key(KeyEvent.KEYCODE_FORWARD_DEL, false, false, false) }
            shown = ""
            return true
        }
        override fun performEditorAction(action: Int): Boolean { Native.key(KeyEvent.KEYCODE_ENTER, false, false, false); return true }
    }
}
