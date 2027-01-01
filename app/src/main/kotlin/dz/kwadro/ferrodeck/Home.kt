package dz.kwadro.ferrodeck

import android.annotation.SuppressLint
import android.app.ActivityManager
import android.content.Context
import android.graphics.BitmapFactory
import android.graphics.Outline
import android.os.StatFs
import android.view.Gravity
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.ViewOutlineProvider
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import java.io.File
import java.nio.file.Files
import java.nio.file.LinkOption.NOFOLLOW_LINKS
import java.util.Locale
import kotlin.concurrent.thread

/** Where everything starts: what you can open, what is running, and what you can add. */
@SuppressLint("ViewConstructor")
class Home(context: Context, private val act: Actions) : ScrollView(context) {
    interface Actions {
        fun start(kind: Int, command: String = "", name: String = names[kind])
        fun pick(id: Int)
        fun askClose(id: Int)
        fun install(code: String)
        fun share()
        fun askStay()
        fun askOver()
        /** Shrinks to a small window when the user leaves, because phones do not freeze what is visible. */
        var small: Boolean
        fun askMove()
        fun askRepo()
        fun askForget(repo: String)
        val shared: Boolean
        val stays: Boolean
        val over: Boolean
        val canMove: Boolean
        /** How much Claude may do without asking; empty asks first. */
        var mode: String
        fun askBypass()
    }

    private class Mode(val id: String, val name: String, val words: String)
    private val modes = listOf(
        Mode("", "Ask", "Claude asks before it changes files or runs commands"),
        Mode("plan", "Plan", "Claude looks and makes a plan, and changes nothing until you agree"),
        Mode("acceptEdits", "Edits", "Claude changes files freely and asks before most commands"),
        Mode("auto", "Auto", "Claude works on its own, and a safety check stops risky steps"),
        Mode(BYPASS, "Bypass", "Claude never asks. It can delete or change any of your files"),
    )

    /** Joined to the Claude slab, because it decides what that button starts. */
    private fun permissions() = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        val row = LinearLayout(context).apply { background = shape(this, Ink.ground, 12, Ink.edge); setPadding(dp(4), dp(4), dp(4), dp(4)) }
        for (m in modes) {
            val on = m.id == act.mode
            val color = if (m.id == BYPASS) Ink.alarm else Ink.claude
            row.addView(label(context, m.name, 15f, if (on || m.id == BYPASS) color else Ink.quiet, true).apply {
                gravity = Gravity.CENTER
                background = if (on) chosen(this, color, 9) else plate(this, Ink.ground, 9, Ink.ground)
                isSingleLine = true
                isSelected = on
                contentDescription = "${m.name}. ${m.words}"
                setOnClickListener { if (m.id == BYPASS && !on) act.askBypass() else { act.mode = m.id; redraw() } }
            }.springy().asButton(), LinearLayout.LayoutParams(0, dp(48), if (m.name.length > 5) 1.3f else 1f))
        }
        addView(row)
        val now = modes.firstOrNull { it.id == act.mode } ?: modes[0]
        addView(label(context, now.words, 14f, if (now.id == BYPASS) Ink.alarm else Ink.quiet), LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(6) })
    }

    companion object { const val BYPASS = "bypassPermissions" }

    /** What `kit` installs, and a file that shows it is there. */
    private class Kit(val name: String, val words: String, val mark: Int, val kit: String, val file: String)
    private val kits = listOf(
        Kit("Python", "Scripts, data, bots", R.drawable.python, "python", "usr/bin/pip3"),
        Kit("Node.js", "Websites and web tools", R.drawable.node, "node", "usr/bin/node"),
        Kit("Popular tools", "tmux, ffmpeg, gh and more", R.drawable.prompt, "popular", "usr/bin/tmux"),
        Kit("Rust", "Fast programs", R.drawable.rust, "rust", "usr/bin/cargo"),
        Kit("C and C++", "Compilers and CMake", R.drawable.cpp, "cpp", "usr/bin/cmake"),
        Kit("Android apps", "Build APKs on the phone, 280 MB", R.drawable.android, "android", "opt/android-sdk/licenses"),
    )

    private val page = LinearLayout(context).apply { orientation = LinearLayout.VERTICAL; setPadding(dp(16), dp(20), dp(16), dp(32)); clipToPadding = false; clipChildren = false }
    private val lines = mutableMapOf<Int, android.widget.TextView>()
    private var ubuntu: Slab? = null

    init {
        isVerticalScrollBarEnabled = false
        addView(page)
        thread { if (Native.repoIcons()) post { redraw() } }
    }

    private fun add(v: View, top: Int) = page.addView(v, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(top) })

    private fun heading(words: String) = add(label(context, words, 20f, bold = true).apply { isAccessibilityHeading = true }, 28)

    private fun has(path: String) = Files.exists(context.filesDir.toPath().resolve("ubuntu/$path"), NOFOLLOW_LINKS)

    private fun state() = LinearLayout(context).apply {
        val memory = ActivityManager.MemoryInfo().also { context.getSystemService(ActivityManager::class.java).getMemoryInfo(it) }
        val gb = { n: Long -> String.format(Locale.US, "%.1f GB", n / 1e9) }
        for ((mark, words) in listOf(R.drawable.memory to "${gb(memory.availMem)} RAM free", R.drawable.storage to "${gb(StatFs(context.filesDir.path).availableBytes)} storage free"))
            addView(label(context, words, 13f, Ink.quiet).apply {
                background = shape(this, Ink.raised, 99, Ink.edge)
                setPadding(dp(10), dp(5), dp(12), dp(5))
                compoundDrawablePadding = dp(6)
                setCompoundDrawablesRelative(context.getDrawable(mark)!!.apply { setBounds(0, 0, dp(15), dp(15)) }, null, null, null)
            }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginEnd = dp(8) })
    }

    private fun open(kind: Int) = tabs.any { it.kind == kind }.let { pill(context, if (it) "Active" else "Ready", Ink.places[kind], it) }

    /** Looks like a button, but the whole row is what you press. */
    private fun chip(words: String, plus: Boolean = false) = label(context, words, 15f, bold = true).apply {
        background = shape(this, Ink.pressed, 9, Ink.edge)
        setPadding(dp(14), dp(8), dp(14), dp(9))
        compoundDrawablePadding = dp(6)
        if (plus) setCompoundDrawablesRelative(context.getDrawable(R.drawable.plus)!!.apply { setBounds(0, 0, dp(16), dp(16)) }, null, null, null)
    }

    private fun picture(owner: String) = icon(context, R.drawable.github).apply {
        BitmapFactory.decodeFile(File(context.filesDir, "github/$owner.png").path)?.let(::setImageBitmap)
        clipToOutline = true
        outlineProvider = object : ViewOutlineProvider() {
            override fun getOutline(v: View, o: Outline) = o.setRoundRect(0, 0, v.width, v.height, dp(7).toFloat())
        }
    }

    /** Opens the project's folder, fetching the code the first time. Rust only lets safe names into the list. */
    private fun clone(repo: String) = """d=~/github/$repo; if [ ! -e "${'$'}d/.git/index" ]; then
        command -v git >/dev/null || { apt-get update && apt-get install -y git ca-certificates; }
        rm -rf "${'$'}d.part"; git clone --depth 1 https://github.com/$repo "${'$'}d.part" && mv "${'$'}d.part" "${'$'}d" && printf '\nThe code is in %s\nRead its README, or type claude and ask it to set this up.\n' "${'$'}d"; fi
        cd "${'$'}d"; exec bash -l"""

    private var tabs = listOf<Tab>()
    private fun redraw() = show(tabs)

    fun show(tabs: List<Tab>) {
        this.tabs = tabs
        page.removeAllViews()
        lines.clear()
        add(label(context, "Pocket Dev", 30f, bold = true).apply {
            letterSpacing = -0.02f
            isAccessibilityHeading = true
            gravity = Gravity.CENTER_VERTICAL
            compoundDrawablePadding = dp(10)
            setCompoundDrawablesRelative(context.getDrawable(R.drawable.cube)!!.apply { setBounds(0, 0, dp(30), dp(30)) }, null, null, null)
        }, 0)
        add(state(), 8)

        val ready = Native.isReady()
        if (ready) {
            add(Slab(context, "Claude Code", "Say what you want built", Ink.claude, R.drawable.claude, 148, corner = icon(context, R.drawable.prompt)) { act.start(2, "PM=${act.mode} pocket-start chat") }, 20)
            add(permissions(), 10)
        }
        val first = Slab(context, if (ready) "Ubuntu" else "Install Ubuntu", if (ready) "The full Linux" else "Claude Code and Linux run in it. 30 MB download.",
            Ink.ubuntu, R.drawable.ubuntu, if (ready) 124 else 148, if (ready) open(0) else null) { if (ready) act.start(0) else act.install("") }
        val native = Slab(context, "Android", "Fast built-in tools", Ink.android, R.drawable.android, 124, open(1)) { act.start(1) }
        ubuntu = first
        if (ready) {
            val row = LinearLayout(context)
            row.addView(first, LinearLayout.LayoutParams(0, MATCH_PARENT, 1f).apply { marginEnd = dp(10) })
            row.addView(native, LinearLayout.LayoutParams(0, MATCH_PARENT, 1f))
            add(row, 16)
        } else { add(first, 20); add(native, 10) }

        if (tabs.isNotEmpty()) {
            heading("Running now")
            tabs.forEachIndexed { i, t -> add(running(t), if (i == 0) 12 else 8) }
        }
        if (act.canMove) {
            add(item("Bring my Ubuntu here", "Copies everything from the old Pocket Dev", icon(context, R.drawable.swap), chip("Start")) { act.askMove() }, 28)
        }
        if (ready) {
            heading("Add tools to Ubuntu")
            kits.forEachIndexed { i, k ->
                val there = has(k.file)
                add(item(k.name, k.words, icon(context, k.mark), if (there) pill(context, "Added", Ink.quiet, false) else chip("Add", plus = true)) {
                    if (!there) act.start(0, "kit ${k.kit}; exec bash -l", k.name)
                }.apply { isEnabled = !there }, if (i == 0) 12 else 8)
            }
        }
        if (ready) {
            heading("From GitHub")
            Native.repos().lines().filter { it.isNotEmpty() }.forEachIndexed { i, line ->
                val (repo, words) = line.split('\t', limit = 2).let { it[0] to it.getOrElse(1) { "" } }
                val there = has("root/github/$repo/.git/index")
                add(item(repo.substringAfter('/'), words.ifEmpty { "By ${repo.substringBefore('/')}" }, picture(repo.substringBefore('/')), chip(if (there) "Open" else "Add", plus = !there)) {
                    act.start(0, clone(repo), repo.substringAfter('/'))
                }.apply { setOnLongClickListener { act.askForget(repo); true } }, if (i == 0) 12 else 8)
            }
            add(item("Add another", "Paste a link to any GitHub project", icon(context, R.drawable.github), chip("Paste link")) { act.askRepo() }, 8)
        }
        heading("This phone")
        if (ready) add(item("Use from the Claude app", "Send work to this phone from anywhere", icon(context, R.drawable.claude), chip("Connect")) {
            act.start(2, "PM=${act.mode} pocket-start", "Claude app")
        }, 12)
        add(item("Shared folders", if (act.shared) "Projects are in \"Claude Projects\" in your file manager" else "See your projects in the phone's file manager",
            icon(context, R.drawable.folder), if (act.shared) pill(context, "On", Ink.android, true) else chip("Turn on")) { if (!act.shared) act.share() }, if (ready) 8 else 12)
        add(item("Keep running", if (act.stays) "Terminals work while you use other apps. Tap for the root option" else "The phone may pause terminals when you leave",
            icon(context, R.drawable.memory), if (act.stays) pill(context, "On", Ink.android, true) else chip("Turn on")) { act.askStay() }, 8)
        add(item("Small window when you leave", if (act.small) "Stays on screen so the phone does not pause terminals" else "For phones that pause apps. Needs no root",
            icon(context, R.drawable.swap), if (act.small) pill(context, "On", Ink.android, true) else chip("Turn on")) { act.small = !act.small; redraw() }, 8)
        add(item("Answer over other apps", if (act.over) "Requests appear on top of the app you are using" else "Say yes or no without opening Pocket Dev",
            icon(context, R.drawable.prompt), if (act.over) pill(context, "On", Ink.android, true) else chip("Turn on")) { act.askOver() }, 8)
    }

    /** Called while something runs, so the list shows what each terminal is doing. */
    fun refresh() = lines.forEach { (id, view) -> Native.lastLine(id).let { if (view.text.toString() != it) view.text = it } }

    fun progress(part: Float?, words: String, failed: Boolean = false) {
        val slab = ubuntu ?: return
        slab.progress(part)
        slab.title.text = if (part != null) "Setting up Ubuntu" else if (failed) "Try again" else slab.title.text
        slab.words.text = words
    }

    private fun texts(name: String, below: String) = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER_VERTICAL
        setPadding(dp(14), dp(12), dp(4), dp(12))
        addView(label(context, name, 17f, bold = true))
        addView(label(context, below, 14f, Ink.quiet).apply { maxLines = 2; ellipsize = android.text.TextUtils.TruncateAt.END })
    }

    private fun item(name: String, below: String, mark: ImageView, end: View, press: () -> Unit) = LinearLayout(context).apply {
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(68)
        background = plate(this, Ink.raised, 14)
        addView(mark, LinearLayout.LayoutParams(dp(28), dp(28)).apply { marginStart = dp(14) })
        addView(texts(name, below), LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        addView(end, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(6); marginEnd = dp(14) })
        setOnClickListener { press() }
    }.springy().asButton()

    private fun running(t: Tab) = LinearLayout(context).apply {
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(72)
        background = plate(this, Ink.raised, 14)
        val words = texts(t.name, Native.lastLine(t.id))
        (words.getChildAt(0) as android.widget.TextView).setTextColor(Ink.places[t.kind])
        addView(icon(context, marks[t.kind]), LinearLayout.LayoutParams(dp(28), dp(28)).apply { marginStart = dp(14) })
        (words.getChildAt(1) as android.widget.TextView).let { it.typeface = code(context); it.textSize = 13f; it.maxLines = 1; lines[t.id] = it }
        addView(words, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
        addView(icon(context, R.drawable.close).apply {
            scaleType = ImageView.ScaleType.CENTER
            contentDescription = "Close ${t.name}"
            setOnClickListener { act.askClose(t.id) }
        }.asButton(), LinearLayout.LayoutParams(dp(56), dp(56)))
        setOnClickListener { act.pick(t.id) }
    }.springy()
}
