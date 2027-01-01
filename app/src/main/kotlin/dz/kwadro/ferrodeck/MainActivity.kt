package dz.kwadro.ferrodeck

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.PictureInPictureParams
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.PowerManager
import android.provider.Settings
import android.text.InputType
import android.util.Rational
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.Toast
import java.io.File
import java.util.TimeZone

class MainActivity : Activity(), Native.Host, Home.Actions {
    companion object {
        // Kept with the process, not the screen: Android may rebuild the screen while programs run.
        private val tabs = mutableListOf<Tab>()
        private var active = -1
        private const val OLD_APP = "dz.kwadro.pocketdev"
    }

    private lateinit var root: FrameLayout
    private lateinit var column: LinearLayout
    private lateinit var term: TermView
    private lateinit var bar: Tabs
    private lateinit var home: Home
    private lateinit var offers: Offers
    private var sheet: Sheet? = null
    private var sheetId = 0
    private var shownNames = listOf<String>()
    private var watching = false
    private lateinit var cover: LinearLayout
    private lateinit var coverLine: android.widget.TextView

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        Native.app = applicationContext
        Native.init(filesDir.path, cacheDir.path, applicationInfo.nativeLibraryDir, TimeZone.getDefault().id)
        window.setDecorFitsSystemWindows(false)
        root = FrameLayout(this).apply { setBackgroundColor(Ink.ground) }
        root.setOnApplyWindowInsetsListener { v, insets ->
            val i = insets.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.ime() or WindowInsets.Type.displayCutout())
            v.setPadding(i.left, i.top, i.right, i.bottom)
            WindowInsets.CONSUMED
        }
        val keys = KeyRow(this) { term.paste() }
        term = TermView(this, keys)
        offers = Offers(this, ::takeOffer)
        bar = Tabs(this, ::goHome, ::pick, ::askClose) {
            val kind = tabs.firstOrNull { it.id == active }?.kind ?: 1
            if (kind == 2) start(2, "PM=$mode pocket-start chat") else start(kind)
        }
        column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(bar)
            addView(line(context), MATCH_PARENT, dp(1))
            addView(term, LinearLayout.LayoutParams(MATCH_PARENT, 0, 1f).apply { marginStart = dp(8); marginEnd = dp(8) })
            addView(offers)
            addView(line(context), MATCH_PARENT, dp(1))
            addView(keys)
        }
        home = Home(this, this)
        root.addView(column)
        root.addView(home)
        coverLine = label(this, "", 11f, Ink.quiet).apply { gravity = Gravity.CENTER; maxLines = 3; typeface = code(context) }
        cover = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setBackgroundColor(Ink.ground)
            setPadding(dp(8), dp(8), dp(8), dp(8))
            addView(icon(context, R.drawable.cube), LinearLayout.LayoutParams(dp(32), dp(32)))
            addView(label(context, "Running", 14f, bold = true).apply { gravity = Gravity.CENTER }, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(6) })
            addView(coverLine, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(4) })
            visibility = View.GONE
        }
        root.addView(cover, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        setContentView(root)
        Native.host = this
        if (Native.progress().startsWith("1")) watch()
        if (active >= 0 && tabs.any { it.id == active }) pick(active) else goHome()
    }

    override fun onResume() {
        super.onResume()
        resumed = true
        place()
        shrinkable()
        // The same requests are on this screen now.
        // "Keep running" may have been turned on just now.
        if (tabs.isNotEmpty()) startForegroundService(Intent(this, KeepAlive::class.java))
        term.onResume()
        if (atHome && !watching) home.show(tabs)
        nextRequest()
    }
    override fun onPause() {
        resumed = false
        Native.onScreen = false
        term.onPause()
        // Requests still waiting follow the user to the next app.
        synchronized(Native.pending) { Native.pending.toMap() }.forEach { (id, r) -> Asking.show(applicationContext, id, r) }
        Over.next(applicationContext)
        super.onPause()
    }
    private var resumed = false

    /** Decides where requests are asked: here, or over everything when this window is too small to read them. */
    private fun place() {
        if (!resumed) return
        val part = isInMultiWindowMode || windowManager.currentWindowMetrics.bounds != windowManager.maximumWindowMetrics.bounds
        Native.onScreen = !(part && over)
        if (Native.onScreen) {
            synchronized(Native.pending) { Native.pending.keys.toList() }.forEach { Asking.hide(this, it) }
            Over.hide()
        } else {
            if (sheetId != 0) { sheet?.let(root::removeView); sheet = null; sheetId = 0 }
            Over.next(applicationContext)
        }
    }
    override fun onMultiWindowModeChanged(on: Boolean, c: android.content.res.Configuration) { super.onMultiWindowModeChanged(on, c); place(); nextRequest() }
    override fun onConfigurationChanged(c: android.content.res.Configuration) { super.onConfigurationChanged(c); place(); nextRequest() }

    override var small: Boolean
        get() = prefs.getBoolean("small", false)
        set(v) { prefs.edit().putBoolean("small", v).apply(); shrinkable() }

    private fun shrink() = small && tabs.isNotEmpty()
    private fun shape() = PictureInPictureParams.Builder().setAspectRatio(Rational(4, 3)).apply { if (Build.VERSION.SDK_INT >= 31) setAutoEnterEnabled(shrink()) }.build()
    private fun shrinkable() { runCatching { setPictureInPictureParams(shape()) } }
    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        if (Build.VERSION.SDK_INT < 31 && shrink()) runCatching { enterPictureInPictureMode(shape()) }
    }
    override fun onPictureInPictureModeChanged(on: Boolean, c: android.content.res.Configuration) {
        super.onPictureInPictureModeChanged(on, c)
        // The terminal keeps its size behind the cover, so programs do not redraw for a few columns.
        val size = if (on) windowManager.maximumWindowMetrics.bounds else null
        column.layoutParams = FrameLayout.LayoutParams(size?.width() ?: MATCH_PARENT, size?.height() ?: MATCH_PARENT)
        cover.visibility = if (on) View.VISIBLE else View.GONE
        if (on) coverWords()
    }
    private fun coverWords() { coverLine.text = tabs.lastOrNull()?.let { Native.lastLine(it.id) } ?: "" }

    override fun onDestroy() { if (Native.host === this) Native.host = null; super.onDestroy() }

    @Deprecated("Simple back handling")
    override fun onBackPressed() = when {
        sheet != null && sheetId != 0 -> answer(sheetId, false)
        sheet != null -> hideSheet()
        !atHome -> goHome()
        else -> { if (!shrink() || !runCatching { enterPictureInPictureMode(shape()) }.getOrDefault(false)) moveTaskToBack(true); Unit }
    }

    private fun dp(n: Int) = root.dp(n)

    // Home

    private val atHome get() = home.visibility == View.VISIBLE

    private fun goHome() {
        getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(root.windowToken, 0)
        bar.leave()
        active = -1
        Native.show(-1)
        if (!watching) home.show(tabs)
        // Hidden, not removed: removing it would throw away the drawing surface.
        column.visibility = View.INVISIBLE
        if (!atHome) {
            home.visibility = View.VISIBLE
            if (motion()) { home.alpha = 0f; home.animate().alpha(1f).setDuration(160) }
        }
    }

    override val shared get() = Environment.isExternalStorageManager()
    override val canMove get() = !File(filesDir, "ubuntu.before-move").exists() &&
        runCatching { packageManager.getPackageInfo(OLD_APP, 0) }.isSuccess

    private val prefs by lazy { getSharedPreferences("app", MODE_PRIVATE) }
    override var mode: String
        get() = prefs.getString("mode", "")!!
        set(v) = prefs.edit().putString("mode", v).apply()

    override fun askBypass() = Sheet(this, ::hideSheet).run {
        filterTouchesWhenObscured = true
        panel.addView(label(context, "Let Claude work without asking?", 26f, bold = true))
        gap(8)
        panel.addView(label(context, "It can delete or change any file in Ubuntu and in your shared folders, and run any command. A web page or a file it reads could mislead it. Root and installing apps still ask you every time.", 16f, Ink.quiet))
        gap(20)
        val row = LinearLayout(context)
        row.addView(button(context, "Keep asking", Ink.pressed) { hideSheet() }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginEnd = dp(10) })
        row.addView(HoldButton(context, "Hold to turn on", Ink.alarm) { mode = Home.BYPASS; hideSheet(); home.show(tabs) }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1.3f))
        panel.addView(row)
        present(this, 0)
    }

    override fun share() = startActivity(Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:$packageName")))

    override val stays get() = getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(packageName)
    override val over get() = Settings.canDrawOverlays(this)
    override fun askOver() = startActivity(Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:$packageName")))

    @SuppressLint("BatteryLife")
    override fun askStay() = Sheet(this, ::hideSheet).run {
        panel.addView(label(context, "Keep running in the background", 26f, bold = true))
        gap(8)
        panel.addView(label(context, "Terminals and Claude keep working while you use other apps or turn the screen off. This uses more battery while a terminal is open.", 16f, Ink.quiet))
        gap(8)
        panel.addView(label(context, "Some phones, such as Infinix and Tecno, still pause apps. On a rooted phone, the root option stops that too.", 16f, Ink.quiet))
        gap(20)
        val row = LinearLayout(context)
        row.addView(button(context, "Use root", Ink.pressed) { stayAsRoot() }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginEnd = dp(10) })
        row.addView(button(context, if (stays) "Done" else "Turn on", Ink.blue) {
            hideSheet()
            if (!stays) startActivity(Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, Uri.parse("package:$packageName")))
        }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1.3f))
        panel.addView(row)
        present(this, 0)
    }

    private fun stayAsRoot() = present(approval(this, "Run this as root?", STAY_AS_ROOT, 1, System.currentTimeMillis() + 300_000, cancel = ::hideSheet) { yes ->
        hideSheet()
        if (yes) kotlin.concurrent.thread {
            val code = runCatching {
                ProcessBuilder("su", "-c", STAY_AS_ROOT).redirectErrorStream(true).start().run { outputStream.close(); inputStream.readBytes(); waitFor() }
            }.getOrDefault(-1)
            val words = when (code) {
                0 -> "Done"
                10 -> "Done. Restart the phone to finish."
                3 -> "Your root app does not support modules, so the phone may still pause terminals."
                4 -> "Your root app blocked the change, so the phone may still pause terminals."
                else -> "Root did not work. Is this phone rooted?"
            }
            root.post { Toast.makeText(this, words, Toast.LENGTH_LONG).show(); if (atHome && !watching) home.show(tabs) }
        }
    }, 0)

    override fun install(code: String) {
        startForegroundService(Intent(this, KeepAlive::class.java))
        Native.install(code)
        watch(code.isNotEmpty())
    }

    private fun watch(moving: Boolean = false) {
        watching = true
        val (state, done, total, error) = Native.progress().split("|", limit = 4)
        val part = (done.toFloat() / total.toFloat().coerceAtLeast(1f)).coerceIn(0f, 1f)
        when (state) {
            "1" -> {
                home.progress(part, if (moving) "${done.toLong() / 1_000_000} MB copied. Keep both apps open." else "Keep Pocket Dev open, this takes a minute or two.")
                root.postDelayed({ watch(moving) }, 150)
            }
            "2" -> { watching = false; rest(); home.show(tabs); Toast.makeText(this, "Ubuntu is ready", Toast.LENGTH_SHORT).show() }
            else -> { watching = false; rest(); home.show(tabs); home.progress(null, error, true) }
        }
    }

    /** Nothing left to keep alive. */
    private fun rest() { if (tabs.isEmpty() && !watching) stopService(Intent(this, KeepAlive::class.java)) }

    override fun askMove() = Sheet(this, ::hideSheet).run {
        panel.addView(label(context, "Bring my Ubuntu here", 26f, bold = true))
        gap(8)
        panel.addView(label(context, "Your tools, settings and Claude conversations are copied. The old app is not changed. Type the 8 numbers it shows.", 16f, Ink.quiet))
        gap(16)
        val field = EditText(context).apply {
            inputType = InputType.TYPE_CLASS_NUMBER
            hint = "Code"
            textSize = 30f
            letterSpacing = 0.12f
            gravity = Gravity.CENTER
            setTextColor(Ink.text)
            setHintTextColor(Ink.quiet)
            background = shape(this, Ink.ground, 10)
            minHeight = dp(72)
            filters = arrayOf(android.text.InputFilter.LengthFilter(8))
        }
        panel.addView(field, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        gap(16)
        panel.addView(button(context, "Copy everything", Ink.blue) {
            if (tabs.any { it.kind != 1 }) Toast.makeText(context, "Close the Ubuntu and Claude terminals first", Toast.LENGTH_LONG).show()
            else if (field.text.length == 8) { val code = field.text.toString(); hideSheet(); goHome(); install(code) }
            else field.error = "8 numbers"
        })
        present(this, 0)
        field.requestFocus()
        field.post { getSystemService(InputMethodManager::class.java).showSoftInput(field, 0) }
        Unit
    }

    override fun askRepo() = Sheet(this, ::hideSheet).run {
        panel.addView(label(context, "Add from GitHub", 26f, bold = true))
        gap(8)
        panel.addView(label(context, "It joins the list on this screen. Hold a project in the list to take it off.", 16f, Ink.quiet))
        gap(16)
        val field = EditText(context).apply {
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
            hint = "github.com/owner/name"
            textSize = 17f
            setTextColor(Ink.text)
            setHintTextColor(Ink.quiet)
            background = shape(this, Ink.ground, 10, Ink.edge)
            setPadding(dp(14), 0, dp(14), 0)
            minHeight = dp(56)
            isSingleLine = true
        }
        panel.addView(field, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
        gap(16)
        lateinit var add: android.widget.TextView
        add = button(context, "Add to list", Ink.blue) {
            add.isEnabled = false
            add.text = "Looking it up"
            val link = field.text.toString()
            kotlin.concurrent.thread {
                val error = Native.addRepo(link)
                root.post {
                    if (error.isEmpty() && atHome && !watching) home.show(tabs)
                    if (sheet === this) if (error.isEmpty()) hideSheet() else { field.error = error; add.isEnabled = true; add.text = "Add to list" }
                }
            }
        }
        panel.addView(add)
        present(this, 0)
        field.requestFocus()
        field.post { getSystemService(InputMethodManager::class.java).showSoftInput(field, 0) }
        Unit
    }

    override fun askForget(repo: String) = Sheet(this, ::hideSheet).run {
        panel.addView(label(context, "Take ${repo.substringAfter('/')} off the list?", 26f, bold = true))
        gap(8)
        panel.addView(label(context, "Code you already downloaded stays in Ubuntu.", 16f, Ink.quiet))
        gap(20)
        val row = LinearLayout(context)
        row.addView(button(context, "Keep", Ink.pressed) { hideSheet() }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginEnd = dp(10) })
        row.addView(button(context, "Take off", Ink.alarm) { Native.removeRepo(repo); hideSheet(); home.show(tabs) }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1.3f))
        panel.addView(row)
        present(this, 0)
    }

    // Terminals

    override fun start(kind: Int, command: String, name: String) {
        if (watching && kind != 1) {
            Toast.makeText(this, "Ubuntu is still being set up", Toast.LENGTH_SHORT).show()
            return
        }
        startForegroundService(Intent(this, KeepAlive::class.java))
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != android.content.pm.PackageManager.PERMISSION_GRANTED) requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        val id = Native.open(kind, command)
        if (id < 0) {
            Toast.makeText(this, "This terminal could not start.", Toast.LENGTH_LONG).show()
            return
        }
        val same = tabs.count { it.name == name || it.name.startsWith("$name ") }
        tabs += Tab(id, kind, if (same == 0) name else "$name ${same + 1}")
        shrinkable()
        pick(id)
        // Not for the Claude app link: nothing to type there, and the keyboard would shrink its QR code's room
        // until it no longer fits, which leaves a copy in the history at each redraw.
        if (!command.endsWith("pocket-start")) term.post { term.showKeyboard() }
    }

    override fun pick(id: Int) {
        active = id
        column.visibility = View.VISIBLE
        home.visibility = View.GONE
        Native.show(id)
        bar.show(tabs, active)
        showOffers()
        term.requestFocus()
    }

    private fun showOffers() = offers.show(Native.offers(tabs.any { it.id == active && it.kind != 1 }))

    private fun takeOffer(kind: Char, index: Int) {
        val text = Native.takeOffer(index)
        showOffers()
        when (kind) {
            'c' -> start(2, text, "Claude")
            'u' -> start(0, text)
        }
    }

    private fun close(id: Int) {
        val at = tabs.indexOfFirst { it.id == id }
        if (at < 0) return
        Native.close(id)
        tabs.removeAt(at)
        shrinkable()
        rest()
        when {
            atHome -> if (!watching) home.show(tabs)
            tabs.isEmpty() -> goHome()
            else -> pick(if (id == active) tabs[at.coerceAtMost(tabs.size - 1)].id else active)
        }
    }

    override fun askClose(id: Int) = Sheet(this, ::hideSheet).run {
        val tab = tabs.firstOrNull { it.id == id } ?: return
        panel.addView(label(context, "Close ${tab.name}?", 26f, bold = true))
        gap(8)
        panel.addView(label(context, "Programs running in it will stop.", 16f, Ink.quiet))
        gap(20)
        val row = LinearLayout(context)
        row.addView(button(context, "Keep", Ink.pressed) { hideSheet() }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginEnd = dp(10) })
        row.addView(button(context, "Close", Ink.alarm) { hideSheet(); close(id) }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1.3f))
        panel.addView(row)
        present(this, 0)
    }

    // Sheets and requests

    private fun present(next: Sheet, id: Int) {
        sheet?.let(root::removeView)
        sheet = next
        sheetId = id
        root.addView(next, FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
    }

    private fun hideSheet() {
        sheet?.let(root::removeView)
        sheet = null
        sheetId = 0
        nextRequest()
    }

    private fun nextRequest() {
        if (sheetId != 0 || !Native.onScreen) return
        val (id, request, count) = synchronized(Native.pending) {
            val first = Native.pending.entries.firstOrNull() ?: return
            Triple(first.key, first.value, Native.pending.size)
        }
        getSystemService(InputMethodManager::class.java).hideSoftInputFromWindow(root.windowToken, 0)
        present(approval(this, request.title, request.detail, count, request.ends) { answer(id, it) }, id)
    }

    private fun answer(id: Int, allowed: Boolean) {
        synchronized(Native.pending) { Native.pending.remove(id) }
        Native.answer(id, allowed)
        if (sheetId == id) hideSheet()
    }

    // Called from Rust, on its own threads

    override fun changed() {
        term.requestRender()
        root.post {
            Native.takeClipboard()?.let(term::copy)
            tabs.filter { Native.exited(it.id) }.forEach { close(it.id) }
            if (isInPictureInPictureMode) coverWords()
            if (atHome) home.refresh() else { showOffers(); bar.news() }
        }
    }
    override fun open(url: String) = runOnUiThread { runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) } }
    override fun ask(id: Int) = runOnUiThread(::nextRequest)
    override fun dismiss(id: Int) = runOnUiThread { if (sheetId == id) hideSheet() }
}
