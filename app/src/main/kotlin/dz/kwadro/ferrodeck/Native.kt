package dz.kwadro.ferrodeck

/** Everything here runs in Rust: see rust/src/android.rs. */
object Native {
    interface Host {
        fun changed()
        fun open(url: String)
        fun ask(id: Int)
        fun dismiss(id: Int)
    }

    class Request(val title: String, val detail: String, val ends: Long) { val asked = android.os.SystemClock.elapsedRealtime() }

    /** Set while the screen exists. Requests that arrive without one wait in [pending]. */
    @Volatile var host: Host? = null
    /** True while the user is looking at this app. */
    @Volatile var onScreen = false
    val pending = LinkedHashMap<Int, Request>()
    lateinit var app: android.content.Context

    init { System.loadLibrary("ferrodeck") }

    @JvmStatic external fun init(files: String, cache: String, lib: String, zone: String)
    @JvmStatic external fun isReady(): Boolean
    @JvmStatic external fun install(code: String)
    @JvmStatic external fun progress(): String
    @JvmStatic external fun repos(): String
    @JvmStatic external fun addRepo(link: String): String
    @JvmStatic external fun removeRepo(name: String)
    @JvmStatic external fun repoIcons(): Boolean
    @JvmStatic external fun open(kind: Int, command: String): Int
    @JvmStatic external fun lastLine(id: Int): String
    @JvmStatic external fun show(id: Int)
    @JvmStatic external fun close(id: Int)
    @JvmStatic external fun exited(id: Int): Boolean
    @JvmStatic external fun title(id: Int): String
    @JvmStatic external fun type(text: String, ctrl: Boolean, alt: Boolean)
    @JvmStatic external fun paste(text: String)
    @JvmStatic external fun key(code: Int, ctrl: Boolean, alt: Boolean, shift: Boolean): Boolean
    @JvmStatic external fun scroll(dy: Float, x: Float, y: Float): Boolean
    @JvmStatic external fun select(x: Float, y: Float, start: Boolean)
    @JvmStatic external fun takeSelection(): String?
    @JvmStatic external fun offers(ubuntu: Boolean): String
    @JvmStatic external fun takeOffer(index: Int): String
    @JvmStatic external fun takeClipboard(): String?
    @JvmStatic external fun answer(id: Int, allowed: Boolean)
    @JvmStatic external fun surfaceCreated(px: Float): String
    @JvmStatic external fun surfaceChanged(w: Int, h: Int)
    @JvmStatic external fun textSize(px: Float)
    @JvmStatic external fun draw()

    // Called from Rust, on any thread.
    @JvmStatic fun onChanged() { host?.changed() }
    @JvmStatic fun onOpen(url: String) { host?.open(url) }
    @JvmStatic fun onAsk(id: Int, title: String, detail: String) {
        val request = Request(title, detail, System.currentTimeMillis() + 300_000)
        synchronized(pending) { pending[id] = request }
        if (!onScreen) { Asking.show(app, id, request); Over.next(app) }
        host?.ask(id)
    }
    @JvmStatic fun packageOf(apk: String): String = app.packageManager.getPackageArchiveInfo(apk, 0)?.packageName ?: ""
    @JvmStatic fun onDismiss(id: Int) {
        synchronized(pending) { pending.remove(id) }
        Asking.hide(app, id)
        Over.hide(id)
        Over.next(app)
        host?.dismiss(id)
    }
}
