package dz.kwadro.ferrodeck

import android.annotation.SuppressLint
import android.content.Context
import android.content.res.ColorStateList
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.drawable.ClipDrawable
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.LayerDrawable
import android.graphics.drawable.RippleDrawable
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.animation.DecelerateInterpolator
import android.view.animation.LinearInterpolator
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

/** One colour per place, used everywhere that place appears. Red stops things, blue brings things in. */
object Ink {
    val ground = Color.parseColor("#0F1317")
    val raised = Color.parseColor("#181D23")
    val pressed = Color.parseColor("#242C35")
    val edge = Color.parseColor("#2E3741")
    val text = Color.parseColor("#E8EAED")
    val quiet = Color.parseColor("#9BA5B0")
    val onColor = Color.parseColor("#0F1317")
    val claude = Color.parseColor("#E8894F")
    val ubuntu = Color.parseColor("#F07178")
    val android = Color.parseColor("#4ADE80")
    val blue = Color.parseColor("#6FB1FC")
    val sun = Color.parseColor("#FFD966")
    val alarm = Color.parseColor("#FF6B5E")
    val places = listOf(ubuntu, android, claude)
}

val names = listOf("Ubuntu", "Android", "Claude")
val marks = listOf(R.drawable.ubuntu, R.drawable.android, R.drawable.claude)

/** [color] laid thinly over the ground. */
fun tint(color: Int, part: Float): Int {
    fun one(c: Int, g: Int) = (g + (c - g) * part).toInt()
    return Color.rgb(one(Color.red(color), Color.red(Ink.ground)), one(Color.green(color), Color.green(Ink.ground)), one(Color.blue(color), Color.blue(Ink.ground)))
}

fun View.dp(n: Int) = (n * resources.displayMetrics.density).toInt()

fun shape(view: View, color: Int, radius: Int, edge: Int = color) =
    GradientDrawable().apply { setColor(color); setStroke(view.dp(1), edge); cornerRadius = view.dp(radius).toFloat() }

fun plate(view: View, color: Int, radius: Int = 10, edge: Int? = null): Drawable {
    val light = Color.luminance(color) > 0.3f
    return RippleDrawable(ColorStateList.valueOf(if (light) 0x33000000 else 0x33FFFFFF), shape(view, color, radius, edge ?: if (light) color else Ink.edge), null)
}

/** The chosen one of several: its colour as an outline and a thin wash. */
fun chosen(view: View, color: Int, radius: Int = 10) = plate(view, tint(color, 0.2f), radius, color)

fun icon(context: Context, res: Int, color: Int? = null) = ImageView(context).apply {
    setImageResource(res)
    color?.let(::setColorFilter)
}

/** A line between the terminal and the controls around it. */
fun line(context: Context) = View(context).apply { setBackgroundColor(Ink.edge) }

fun dot(view: View, color: Int) = GradientDrawable().apply { shape = GradientDrawable.OVAL; setColor(color); setSize(view.dp(7), view.dp(7)) }

/** A small state, such as "Active", with a dot when it is live. */
fun pill(context: Context, words: String, color: Int, live: Boolean) = label(context, words, 13f, color, true).apply {
    background = shape(this, tint(color, 0.14f), 99, tint(color, 0.4f))
    setPadding(dp(9), dp(3), dp(9), dp(4))
    compoundDrawablePadding = dp(5)
    if (live) setCompoundDrawablesRelativeWithIntrinsicBounds(dot(this, color), null, null, null)
}

fun label(context: Context, words: CharSequence, sp: Float, color: Int = Ink.text, bold: Boolean = false) = TextView(context).apply {
    text = words
    textSize = sp
    setTextColor(color)
    if (bold) typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
}

fun code(context: Context): Typeface = Typeface.createFromAsset(context.assets, "JetBrainsMono-Regular.ttf")

fun motion() = android.animation.ValueAnimator.areAnimatorsEnabled()

/** Things give a little under the finger. */
@SuppressLint("ClickableViewAccessibility")
fun <V : View> V.springy(): V {
    setOnTouchListener { v, e ->
        if (motion()) when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> v.animate().scaleX(0.97f).scaleY(0.97f).setDuration(80)
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> v.animate().scaleX(1f).scaleY(1f).setDuration(160)
        }
        false
    }
    return this
}

fun <V : View> V.asButton(): V {
    accessibilityDelegate = object : View.AccessibilityDelegate() {
        override fun onInitializeAccessibilityNodeInfo(v: View, i: android.view.accessibility.AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(v, i)
            i.className = android.widget.Button::class.java.name
        }
    }
    return this
}

fun button(context: Context, words: String, color: Int, press: () -> Unit) =
    label(context, words, 17f, if (Color.luminance(color) > 0.3f) Ink.onColor else Ink.text, true).apply {
        gravity = Gravity.CENTER
        minHeight = dp(56)
        setPadding(dp(16), dp(8), dp(16), dp(8))
        background = plate(this, color)
        setOnClickListener { press() }
    }.springy().asButton()

/** A big place to go, lit in its colour. The light can fill from the left to show progress. */
@SuppressLint("ViewConstructor")
class Slab(context: Context, title: String, words: String, color: Int, mark: Int, tall: Int, state: View? = null, corner: View? = null, press: () -> Unit) : LinearLayout(context) {
    private val light = GradientDrawable(GradientDrawable.Orientation.BL_TR, intArrayOf(tint(color, 0.1f), tint(color, 0.16f), tint(color, 0.36f)))
        .apply { cornerRadius = dp(18).toFloat(); setStroke(dp(2), tint(color, 0.85f)) }
    private val fill = ClipDrawable(light, Gravity.START, ClipDrawable.HORIZONTAL).apply { level = 10000 }
    val title = label(context, title, 26f, bold = true).apply { letterSpacing = -0.01f }
    val words = label(context, words, 15f, 0xFFC0C7CE.toInt())

    init {
        orientation = VERTICAL
        minimumHeight = dp(tall)
        setPadding(dp(18), dp(16), dp(14), dp(14))
        background = RippleDrawable(ColorStateList.valueOf(0x33FFFFFF), LayerDrawable(arrayOf(shape(this, Ink.raised, 18, Ink.edge), fill)), null)
        elevation = dp(10).toFloat()
        outlineSpotShadowColor = color
        outlineAmbientShadowColor = color
        addView(LinearLayout(context).apply {
            addView(icon(context, mark), LayoutParams(dp(34), dp(34)))
            addView(View(context), LayoutParams(0, 1, 1f))
            state?.let { addView(it) }
        })
        addView(View(context), LayoutParams(1, dp(8), 1f))
        addView(this.title)
        addView(LinearLayout(context).apply {
            gravity = Gravity.BOTTOM
            addView(this@Slab.words, LayoutParams(0, WRAP_CONTENT, 1f))
            corner?.let { addView(it, LayoutParams(dp(26), dp(26))) }
        })
        setOnClickListener { press() }
        springy().asButton()
    }

    fun progress(part: Float?) {
        fill.level = ((part ?: 1f) * 10000).toInt().coerceIn(0, 10000)
        isClickable = part == null
    }
}

/** The keys a phone keyboard lacks. Ctrl and Alt stay on until the next key. Stop is Ctrl+C. */
@SuppressLint("ViewConstructor")
class KeyRow(context: Context, paste: () -> Unit) : LinearLayout(context) {
    private var ctrl = false
    private var alt = false
    private val top = LinearLayout(context)
    private val bottom = LinearLayout(context)
    private val ctrlKey: TextView
    private val altKey: TextView

    init {
        orientation = VERTICAL
        setPadding(dp(4), dp(4), dp(4), dp(4))
        addView(top)
        addView(bottom)
        fun send(code: Int): () -> Unit = { val (c, a) = take(); Native.key(code, c, a, false) }
        fun text(s: String): () -> Unit = { val (c, a) = take(); Native.type(s, c, a) }
        add(top, "stop", "Stop the running program", Ink.alarm) { take(); Native.type("c", true, false) }
        add(top, "esc", "Escape", press = send(KeyEvent.KEYCODE_ESCAPE))
        add(top, "tab", "Tab, completes a name", press = send(KeyEvent.KEYCODE_TAB))
        ctrlKey = add(top, "ctrl", "Control") { ctrl = !ctrl; mark() }
        altKey = add(top, "alt", "Alt") { alt = !alt; mark() }
        add(top, "paste", "Paste", Ink.blue, press = paste)
        for (s in listOf("/", "-", "|", "~")) add(bottom, s, s, press = text(s))
        add(bottom, "←", "Left", repeats = true, press = send(KeyEvent.KEYCODE_DPAD_LEFT))
        add(bottom, "↓", "Down, next command", repeats = true, press = send(KeyEvent.KEYCODE_DPAD_DOWN))
        add(bottom, "↑", "Up, previous command", repeats = true, press = send(KeyEvent.KEYCODE_DPAD_UP))
        add(bottom, "→", "Right", repeats = true, press = send(KeyEvent.KEYCODE_DPAD_RIGHT))
    }

    fun take(): Pair<Boolean, Boolean> {
        val now = ctrl to alt
        if (ctrl || alt) { ctrl = false; alt = false; post { mark() } }
        return now
    }

    private fun mark() {
        for ((key, on) in listOf(ctrlKey to ctrl, altKey to alt)) {
            key.background = if (on) chosen(key, Ink.sun, 8) else plate(key, Ink.raised, 8)
            key.setTextColor(if (on) Ink.sun else Ink.text)
            key.isSelected = on
        }
    }

    @SuppressLint("ClickableViewAccessibility")
    private fun add(row: LinearLayout, name: String, spoken: String, color: Int = Ink.text, repeats: Boolean = false, press: () -> Unit): TextView {
        val key = label(context, name, 15f, color, true).apply {
            gravity = Gravity.CENTER
            background = plate(this, Ink.raised, 8)
            contentDescription = spoken
            setOnClickListener { performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP); press() }
        }
        if (repeats) {
            val again = object : Runnable { override fun run() { press(); key.postDelayed(this, 45) } }
            key.setOnLongClickListener { again.run(); true }
            key.setOnTouchListener { _, e ->
                if (e.actionMasked == MotionEvent.ACTION_UP || e.actionMasked == MotionEvent.ACTION_CANCEL) key.removeCallbacks(again)
                false
            }
        }
        row.addView(key, LayoutParams(0, dp(44), 1f).apply { setMargins(dp(2), dp(2), dp(2), dp(2)) })
        return key
    }
}

/** After a command fails: ways out, the likeliest first. A fix is typed at the prompt, Enter stays with the user. */
@SuppressLint("ViewConstructor")
class Offers(context: Context, private val pick: (kind: Char, index: Int) -> Unit) : HorizontalScrollView(context) {
    private val row = LinearLayout(context).apply { setPadding(dp(8), dp(6), dp(2), dp(2)) }
    private var shown = ""

    init { isHorizontalScrollBarEnabled = false; visibility = GONE; addView(row) }

    fun show(offers: String) {
        if (offers == shown) return
        shown = offers
        visibility = if (offers.isEmpty()) GONE else VISIBLE
        row.removeAllViews()
        if (offers.isEmpty()) return
        scrollTo(0, 0)
        offers.lines().forEachIndexed { i, line ->
            val command = line.drop(1)
            val install = command.startsWith("apt install")
            val (verb, color) = when {
                line[0] == 'c' -> "Ask Claude why" to Ink.claude
                line[0] == 'u' -> "Open in Ubuntu" to Ink.ubuntu
                install -> "Install" to Ink.blue
                else -> "Use" to Ink.sun
            }
            // The first is the answer, so it is lit; the rest wait.
            val main = i == 0
            val chip = LinearLayout(context).apply {
                gravity = Gravity.CENTER_VERTICAL
                background = if (main) chosen(this, color) else plate(this, Ink.raised)
                setPadding(dp(14), 0, dp(14), 0)
                addView(label(context, verb, 15f, color, true))
                if (line[0] == 't') addView(label(context, if (install) command.substringAfterLast(' ') else command, 15f).apply {
                    typeface = code(context)
                    isSingleLine = true
                    maxWidth = dp(230)
                    ellipsize = android.text.TextUtils.TruncateAt.END
                }, LinearLayout.LayoutParams(WRAP_CONTENT, WRAP_CONTENT).apply { marginStart = dp(8) })
                contentDescription = if (line[0] == 't') "$verb $command. Typed at the prompt, press Enter to run it." else verb
                setOnClickListener { performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP); pick(line[0], i) }
            }.springy().asButton()
            row.addView(chip, LinearLayout.LayoutParams(WRAP_CONTENT, dp(48)).apply { marginEnd = dp(8) })
        }
        announceForAccessibility("The command failed. Suggestions are above the keys.")
    }
}

class Tab(val id: Int, val kind: Int, var name: String)

/** Home, then one tab per terminal in its own colour. The open one carries its close button. */
@SuppressLint("ViewConstructor")
class Tabs(context: Context, home: () -> Unit, private val pick: (Int) -> Unit, private val close: (Int) -> Unit, private val more: () -> Unit) : LinearLayout(context) {
    private val row = LinearLayout(context)
    private var shown = -1
    /** The last line each terminal had when it was left, and the dot that says it has moved on. */
    private val seen = mutableMapOf<Int, String>()
    private val dots = mutableMapOf<Int, View>()
    private val scroller = HorizontalScrollView(context).apply { isHorizontalScrollBarEnabled = false; addView(row) }

    init {
        setPadding(dp(4), dp(2), dp(4), dp(2))
        addView(ImageView(context).apply {
            setImageResource(R.drawable.home)
            scaleType = ImageView.ScaleType.CENTER
            contentDescription = "Home, start something new"
            background = plate(this, Ink.raised)
            setOnClickListener { home() }
        }.springy().asButton(), LayoutParams(dp(52), dp(44)).apply { setMargins(dp(4), dp(2), dp(8), dp(2)) })
        addView(scroller, LayoutParams(0, dp(48), 1f))
    }

    fun show(tabs: List<Tab>, active: Int) {
        if (shown != active) { leave(); shown = active }
        seen.keys.retainAll(tabs.map { it.id }.toSet())
        dots.clear()
        row.removeAllViews()
        for (tab in tabs) {
            val on = tab.id == active
            val color = Ink.places[tab.kind]
            val chip = LinearLayout(context).apply {
                gravity = Gravity.CENTER_VERTICAL
                background = if (on) chosen(this, color) else plate(this, Ink.raised, edge = Ink.raised)
                contentDescription = tab.name
                isSelected = on
                setPadding(dp(12), 0, if (on) 0 else dp(12), 0)
                addView(icon(context, marks[tab.kind], if (on) color else Ink.quiet), LayoutParams(dp(20), dp(20)).apply { marginEnd = dp(8) })
                addView(label(context, tab.name, 15f, if (on) color else Ink.quiet, true).apply {
                    maxWidth = dp(170)
                    isSingleLine = true
                    ellipsize = android.text.TextUtils.TruncateAt.MIDDLE
                })
                if (on) addView(icon(context, R.drawable.close, color).apply {
                    scaleType = ImageView.ScaleType.CENTER_INSIDE
                    setPadding(dp(11), dp(11), dp(11), dp(11))
                    contentDescription = "Close ${tab.name}"
                    setOnClickListener { close(tab.id) }
                }.asButton(), LayoutParams(dp(44), MATCH_PARENT))
                else addView(View(context).apply { background = dot(this, color); visibility = GONE; dots[tab.id] = this },
                    LayoutParams(dp(7), dp(7)).apply { marginStart = dp(10) })
                setOnClickListener { pick(tab.id) }
            }
            row.addView(chip, LayoutParams(WRAP_CONTENT, dp(44)).apply { setMargins(0, dp(2), dp(6), dp(2)) })
            if (on) post { scroller.smoothScrollTo((chip.left - dp(24)).coerceAtLeast(0), 0) }
        }
        row.addView(icon(context, R.drawable.plus).apply {
            scaleType = ImageView.ScaleType.CENTER
            contentDescription = "New terminal like this one"
            background = plate(this, Ink.raised)
            setOnClickListener { more() }
        }.springy().asButton(), LayoutParams(dp(44), dp(44)).apply { setMargins(0, dp(2), dp(6), dp(2)) })
        news()
    }

    /** Remembers what the open terminal shows, because it is about to be out of sight. */
    fun leave() { if (shown >= 0) seen[shown] = Native.lastLine(shown); shown = -1 }

    fun news() = dots.forEach { (id, dot) ->
        val fresh = Native.lastLine(id) != seen.getOrPut(id) { Native.lastLine(id) }
        if (fresh && dot.visibility == GONE) (dot.parent as View).run { contentDescription = "$contentDescription, new output" }
        if (fresh) dot.visibility = VISIBLE
    }
}

/** A panel that rises from the bottom edge, near the thumb. Touching outside it means no. */
@SuppressLint("ViewConstructor")
class Sheet(context: Context, private val cancel: () -> Unit) : FrameLayout(context) {
    val panel = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(20), dp(24), dp(20), dp(20))
        background = GradientDrawable().apply { setColor(Ink.raised); val r = dp(22).toFloat(); cornerRadii = floatArrayOf(r, r, r, r, 0f, 0f, 0f, 0f) }
        isClickable = true
    }

    init {
        setBackgroundColor(0xCC080B0C.toInt())
        setOnClickListener { cancel() }
        addView(panel, LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.BOTTOM))
        if (motion()) {
            alpha = 0f
            panel.translationY = dp(80).toFloat()
            animate().alpha(1f).setDuration(140)
            panel.animate().translationY(0f).setDuration(260).setInterpolator(DecelerateInterpolator(2.4f))
        }
    }

    fun gap(n: Int) = panel.addView(View(context), LinearLayout.LayoutParams(1, dp(n)))
}

/** What a root command can do, in plain words. Only a hint: the full command is always shown. */
private val harms = listOf(
    Regex("""\brm\b|\brmdir\b|\bunlink\b|-delete\b""") to "This deletes files.",
    Regex("""\bdd\b|\bmkfs|\bflash|\bfastboot\b|/dev/block|\bwipe""") to "This can erase the phone or stop it from starting.",
    Regex("""\breboot\b|\bshutdown\b|\bsvc power""") to "This restarts or turns off the phone.",
    Regex("""\bpm (uninstall|clear|disable)|\buninstall\b""") to "This removes an app or its data.",
    Regex("""\bmount\b|\bsetenforce\b|\bmagisk\b|\bsetprop\b""") to "This changes how the system works.",
    Regex("""\bchmod\b|\bchown\b|\bmv\b|>""") to "This changes files.",
)

fun harm(command: String) = harms.firstOrNull { it.first.containsMatchIn(command) }?.second

/** The program stands out, options recede, and the words that do damage are red. */
private fun painted(command: String): CharSequence {
    val out = SpannableStringBuilder(command)
    fun paint(r: IntRange, color: Int) = out.setSpan(ForegroundColorSpan(color), r.first, r.last + 1, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    Regex("""(^|[|;&\n]\s*)([\w./-]+)""").findAll(command).forEach { paint(it.groups[2]!!.range, Ink.blue) }
    Regex("""(?<=\s)--?[\w-]+""").findAll(command).forEach { paint(it.range, Ink.sun) }
    Regex("""'[^']*'|"[^"]*"""").findAll(command).forEach { paint(it.range, Ink.android) }
    harms.dropLast(1).forEach { (word, _) -> word.findAll(command).forEach { paint(it.range, Ink.alarm) } }
    return out
}

/** Fills while held and acts when full, so a stray tap cannot run something destructive. */
@SuppressLint("ViewConstructor", "ClickableViewAccessibility")
class HoldButton(context: Context, words: String, color: Int, private val act: () -> Unit) : FrameLayout(context) {
    // Deep shades of the colour: the words stay readable before, during and after the fill.
    private val fill = ClipDrawable(shape(this, tint(color, 0.45f), 10, color), Gravity.START, ClipDrawable.HORIZONTAL)
    private val run = android.animation.ValueAnimator.ofInt(0, 10000).apply {
        duration = 900
        interpolator = LinearInterpolator()
        addUpdateListener { fill.level = it.animatedValue as Int }
    }
    private val fire = Runnable { performHapticFeedback(HapticFeedbackConstants.LONG_PRESS); act() }

    init {
        minimumHeight = dp(56)
        background = LayerDrawable(arrayOf(shape(this, tint(color, 0.16f), 10, color), fill))
        addView(label(context, words, 17f, Ink.text, true).apply { gravity = Gravity.CENTER; setPadding(dp(12), dp(8), dp(12), dp(8)) }, LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.CENTER))
        contentDescription = words
        // Screen readers and switches cannot hold: their click counts as the deliberate act.
        setOnClickListener { act() }
        asButton()
        setOnTouchListener { _, e ->
            when (e.actionMasked) {
                MotionEvent.ACTION_DOWN -> if (e.flags and (MotionEvent.FLAG_WINDOW_IS_OBSCURED or MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED) == 0) {
                    run.start(); postDelayed(fire, 900)
                }
                MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> { removeCallbacks(fire); run.cancel(); fill.level = 0 }
            }
            true
        }
    }
}

/** Time left to answer, as a line that shortens. No answer means no. */
private class Countdown(context: Context, private val color: Int, private val ends: Long) : View(context) {
    private val paint = Paint().apply { this.color = this@Countdown.color }
    override fun onDraw(c: Canvas) {
        val left = (ends - System.currentTimeMillis()).coerceAtLeast(0) / 300_000f
        c.drawRect(0f, 0f, width * left, height.toFloat(), paint)
        if (left > 0) postInvalidateDelayed(500)
    }
}

/** Asked before anything runs as root or gets installed. The command is never cut short. */
fun approval(context: Context, title: String, command: String, waiting: Int, ends: Long, cancel: (() -> Unit)? = null, reply: (Boolean) -> Unit) = Sheet(context, cancel ?: { reply(false) }).apply {
    // It can appear under a finger that was typing: a yes in the first moment is not an answer.
    val shown = android.os.SystemClock.uptimeMillis()
    val answer = { yes: Boolean -> if (!yes || android.os.SystemClock.uptimeMillis() - shown > 700) reply(yes) }
    // An overlay from another app could hide the command while the button stays touchable.
    filterTouchesWhenObscured = true
    panel.filterTouchesWhenObscured = true
    val root = "root" in title
    val control = title.startsWith("Let")
    val harm = if (root) harm(command) else null
    val color = when { harm != null -> Ink.alarm; root -> Ink.sun; control -> Ink.android; else -> Ink.blue }

    panel.setPadding(0, 0, 0, dp(20))
    panel.clipToOutline = true
    val head = LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(20), dp(22), dp(20), dp(18))
        setBackgroundColor(color)
        addView(label(context, title, 28f, Ink.onColor, true).apply { letterSpacing = -0.01f })
        val from = harm ?: when { root -> "A program in your terminal is asking for full control of the phone, for this command only."; control -> "A program in your terminal is asking."; else -> "A program in your terminal built or downloaded this app." }
        addView(label(context, from, 16f, Ink.onColor), LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { topMargin = dp(4) })
    }
    panel.addView(head)
    panel.addView(Countdown(context, color, ends), LinearLayout.LayoutParams(MATCH_PARENT, dp(4)).apply { topMargin = dp(4) })
    val words = visible(command)
    val text = label(context, if (root) painted(words) else words, if (control) 16f else 17f).apply {
        if (!control) typeface = code(context)
        setPadding(dp(16), dp(14), dp(16), dp(14))
        setTextIsSelectable(true)
        breakStrategy = android.text.Layout.BREAK_STRATEGY_SIMPLE
        setLineSpacing(0f, 1.15f)
    }
    val box = object : ScrollView(context) {
        override fun onMeasure(w: Int, h: Int) =
            super.onMeasure(w, MeasureSpec.makeMeasureSpec(resources.displayMetrics.heightPixels / 3, MeasureSpec.AT_MOST))
    }.apply { background = shape(this, Ink.ground, 10); addView(text) }
    val sides = { top: Int -> LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT).apply { setMargins(dp(20), dp(top), dp(20), 0) } }
    panel.addView(box, sides(18))
    if (waiting > 1) panel.addView(label(context, "${waiting - 1} more waiting after this", 14f, Ink.quiet), sides(10))
    val row = LinearLayout(context)
    row.addView(button(context, if (root) "Don't run" else "No", Ink.pressed) { answer(false) }, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f).apply { marginEnd = dp(10) })
    val yes = if (harm != null) HoldButton(context, "Hold to run", color) { answer(true) }
        else button(context, if (root) "Run once" else if (control) "Allow" else "Install", color) { answer(true) }.apply { filterTouchesWhenObscured = true }
    row.addView(yes, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1.3f))
    panel.addView(row, sides(18))
}

/** Characters that could disguise a command (text direction, control codes) are shown as codes. */
fun visible(command: String) = buildString {
    command.codePoints().forEach { c ->
        val kind = Character.getType(c)
        if (c != '\n'.code && (kind == Character.FORMAT.toInt() || kind == Character.CONTROL.toInt())) append("⟨U+%04X⟩".format(c))
        else appendCodePoint(c)
    }
}
