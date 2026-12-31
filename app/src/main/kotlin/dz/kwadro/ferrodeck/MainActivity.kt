package dz.kwadro.ferrodeck

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.Settings
import android.text.InputType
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
        setContentView(root)
        Native.host = this
        if (Native.progress().startsWith("1")) watch()
        if (active >= 0 && tabs.any { it.id == active }) pick(active) else goHome()
    }

    override fun onResume() {
        super.onResume()
        Native.onScreen = true
        // The same requests are on this screen now.
        synchronized(Native.pending) { Native.pending.keys.toList() }.forEach { Asking.hide(this, it) }
        term.onResume()
        if (atHome && !watching) home.show(tabs)
        nextRequest()
    }
    override fun onPause() {
        Native.onScreen = false
        term.onPause()
        super.onPause()
    }
    override fun onDestroy() { if (Native.host === this) Native.host = null; super.onDestroy() }

    @Deprecated("Simple back handling")
    override fun onBackPressed() = when {
        sheet != null && sheetId != 0 -> answer(sheetId, false)
        sheet != null -> hideSheet()
        !atHome -> goHome()
        else -> { moveTaskToBack(true); Unit }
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
        pick(id)
        term.post { term.showKeyboard() }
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
        if (sheetId != 0) return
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
            if (atHome) home.refresh() else { showOffers(); bar.news() }
        }
    }
    override fun open(url: String) = runOnUiThread { runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) } }
    override fun ask(id: Int) = runOnUiThread(::nextRequest)
    override fun dismiss(id: Int) = runOnUiThread { if (sheetId == id) hideSheet() }
}
