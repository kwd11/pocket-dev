//! The functions Kotlin calls, and the few things Rust asks Kotlin to do.
use crate::render::{gpu::Gpu, Painter};
use crate::session::{encode_text, Session, Size};
use crate::{bridge, fix, github, setup};
use jni::objects::{GlobalRef, JClass, JString, JValue};
use jni::sys::{jboolean, jfloat, jint, jstring};
use jni::{JNIEnv, JavaVM};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Arc, Mutex, OnceLock};

struct App {
    vm: JavaVM,
    class: GlobalRef,
    files: PathBuf,
    cache: PathBuf,
    lib: PathBuf,
}

static APP: OnceLock<App> = OnceLock::new();
static SESSIONS: Mutex<Vec<(i32, Arc<Session>)>> = Mutex::new(Vec::new());
static ACTIVE: Mutex<Option<Arc<Session>>> = Mutex::new(None);
static SCREEN: Mutex<Option<(Painter, Option<Gpu>, i32, i32)>> = Mutex::new(None);
static SETUP: Mutex<(i32, String)> = Mutex::new((0, String::new()));
static DIRTY: AtomicBool = AtomicBool::new(false);

fn app() -> &'static App {
    APP.get().expect("init is the first call")
}

fn text(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(Into::into).unwrap_or_default()
}

fn java(env: &JNIEnv, s: &str) -> jstring {
    env.new_string(s).map_or(std::ptr::null_mut(), |s| s.into_raw())
}

/// Calls a static Kotlin method from any thread.
fn call(name: &str, signature: &str, args: &[&str], id: Option<i32>) {
    let Ok(mut env) = app().vm.attach_current_thread_as_daemon() else { return };
    let result = env.with_local_frame(8, |env| {
        let strings = args.iter().map(|a| env.new_string(a)).collect::<Result<Vec<_>, _>>()?;
        let values: Vec<JValue> = id.map(JValue::Int).into_iter().chain(strings.iter().map(|s| JValue::Object(s))).collect();
        env.call_static_method(&app().class, name, signature, &values).map(|_| ())
    });
    if let Err(e) = result {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
        eprint_log(&format!("{name}: {e}"));
    }
}

#[link(name = "log")]
extern "C" {
    fn __android_log_write(level: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
}

fn eprint_log(text: &str) {
    let text = std::ffi::CString::new(text.replace('\0', " ")).unwrap_or_default();
    unsafe { __android_log_write(6, c"PocketDev".as_ptr(), text.as_ptr()) };
}

/// At most one request per frame, however fast a program prints.
fn wake() {
    notify(false);
}

fn notify(urgent: bool) {
    let hidden = ACTIVE.lock().unwrap().is_none();
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    if hidden {
        // Nothing is drawn at home; the list of running terminals needs only a few updates a second.
        let mut last = LAST.lock().unwrap();
        if !urgent && last.is_some_and(|t| t.elapsed().as_millis() < 250) {
            return;
        }
        *last = Some(std::time::Instant::now());
    }
    if !DIRTY.swap(true, AcqRel) || hidden || urgent {
        call("onChanged", "()V", &[], None);
    }
}

fn active() -> Option<Arc<Session>> {
    ACTIVE.lock().unwrap().clone()
}

fn grid(painter: &Painter, w: i32, h: i32) -> Size {
    Size { cols: ((w as f32 / painter.cell_w) as u16).max(2), rows: ((h as f32 / painter.cell_h) as u16).max(1) }
}

struct Kotlin;
impl bridge::Phone for Kotlin {
    fn info(&self) -> String {
        let read = |key: &str| {
            let out = std::process::Command::new("/system/bin/getprop").arg(key).output();
            out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
        };
        let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
        format!(
            "{} {}\nAndroid {}, {cores} cores\nPocket Dev {}\n",
            read("ro.product.manufacturer"), read("ro.product.model"), read("ro.build.version.release"), env!("CARGO_PKG_VERSION")
        )
    }
    fn open(&self, url: &str) -> bool {
        call("onOpen", "(Ljava/lang/String;)V", &[url], None);
        true
    }
    fn package_of(&self, apk: &std::path::Path) -> String {
        let Ok(mut env) = app().vm.attach_current_thread_as_daemon() else { return String::new() };
        let name = env.with_local_frame(8, |env| {
            let path = env.new_string(apk.display().to_string())?;
            let name = env.call_static_method(&app().class, "packageOf", "(Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&path)])?.l()?;
            env.get_string(&name.into()).map(String::from)
        });
        let _ = env.exception_clear();
        name.unwrap_or_default()
    }
    fn ask(&self, id: i32, title: &str, detail: &str) {
        call("onAsk", "(ILjava/lang/String;Ljava/lang/String;)V", &[title, detail], Some(id));
    }
    fn dismiss(&self, id: i32) {
        call("onDismiss", "(I)V", &[], Some(id));
    }
}

macro_rules! export {
    ($name:ident ( $env:ident $(, $arg:ident : $type:ty)* ) $(-> $ret:ty)? $body:block) => {
        #[no_mangle]
        pub extern "system" fn $name<'a>(#[allow(unused_mut, unused_variables)] mut $env: JNIEnv<'a>, _: JClass<'a> $(, $arg: $type)*) $(-> $ret)? $body
    };
}

export!(Java_dz_kwadro_ferrodeck_Native_init(env, files: JString<'a>, cache: JString<'a>, lib: JString<'a>, zone: JString<'a>) {
    if APP.get().is_some() { return; }
    std::env::set_var("TZ", text(&mut env, &zone));
    let class = env.find_class("dz/kwadro/ferrodeck/Native").and_then(|c| env.new_global_ref(c)).expect("own class");
    // The real path: shells show the home folder as ~ only when both spellings match.
    let path = |env: &mut JNIEnv, s| { let p = PathBuf::from(text(env, s)); p.canonicalize().unwrap_or(p) };
    let app = App { vm: env.get_java_vm().expect("running VM"), class, files: path(&mut env, &files), cache: path(&mut env, &cache), lib: path(&mut env, &lib) };
    let root = app.files.join("ubuntu");
    if setup::is_ready(&app.files) { let _ = setup::refresh(&root, &app.lib); }
    let _ = APP.set(app);
    // Bound in its own folder: Ubuntu's files are only moved into place once complete.
    let _ = bridge::serve(&self::app().files.join("run/ferrodeck.sock"), Kotlin);
});

export!(Java_dz_kwadro_ferrodeck_Native_isReady(env) -> jboolean { setup::is_ready(&app().files) as jboolean });

export!(Java_dz_kwadro_ferrodeck_Native_lastLine(env, id: jint) -> jstring {
    let session = SESSIONS.lock().unwrap().iter().find(|(i, _)| *i == id).map(|(_, s)| s.clone());
    java(&env, &session.map(|s| s.last_line()).unwrap_or_default())
});

// One "owner/name<tab>description" per line.
export!(Java_dz_kwadro_ferrodeck_Native_repos(env) -> jstring { java(&env, &github::list(&app().files)) });

// Uses the network, so never on the screen's thread. Returns what went wrong, or nothing.
export!(Java_dz_kwadro_ferrodeck_Native_addRepo(env, link: JString<'a>) -> jstring {
    let link = text(&mut env, &link);
    java(&env, &github::add(&app().files, &link).err().unwrap_or_default())
});

export!(Java_dz_kwadro_ferrodeck_Native_removeRepo(env, name: JString<'a>) {
    let name = text(&mut env, &name);
    let _ = github::remove(&app().files, &name);
});

// Uses the network too. True when a new picture arrived.
export!(Java_dz_kwadro_ferrodeck_Native_repoIcons(env) -> jboolean { github::icons(&app().files) as jboolean });

// With a code, Ubuntu comes from the old app; without one, from Ubuntu's own site.
export!(Java_dz_kwadro_ferrodeck_Native_install(env, code: JString<'a>) {
    let code = text(&mut env, &code);
    {
        let mut state = SETUP.lock().unwrap();
        if state.0 == 1 { return; }
        *state = (1, String::new());
    }
    std::thread::spawn(move || {
        let (files, lib) = (&app().files, &app().lib);
        let result = if code.is_empty() { setup::install(files, lib) } else { setup::receive(files, lib, &code, setup::MOVE_PORT) };
        *SETUP.lock().unwrap() = match result { Ok(()) => (2, String::new()), Err(e) => (3, e.to_string()) };
    });
});

// "state|done|total|error"; state is 0 idle, 1 working, 2 finished, 3 failed.
export!(Java_dz_kwadro_ferrodeck_Native_progress(env) -> jstring {
    let state = SETUP.lock().unwrap().clone();
    java(&env, &format!("{}|{}|{}|{}", state.0, setup::DONE.load(Relaxed), setup::TOTAL.load(Relaxed), state.1))
});

export!(Java_dz_kwadro_ferrodeck_Native_open(env, kind: jint, command: JString<'a>) -> jint {
    let a = app();
    let command = text(&mut env, &command);
    let launch = match kind {
        1 => setup::native(&a.files, &a.cache, &a.lib),
        _ => setup::ubuntu(&a.files, &a.cache, &a.lib, &command),
    };
    let size = SCREEN.lock().unwrap().as_ref().map_or(Size { cols: 80, rows: 24 }, |(p, _, w, h)| grid(p, *w, *h));
    let Ok(session) = launch.and_then(|l| Session::start(&l.argv, &l.env, &l.cwd, size, notify)) else { return -1 };
    static NEXT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(1);
    let id = NEXT.fetch_add(1, Relaxed);
    SESSIONS.lock().unwrap().push((id, Arc::new(session)));
    id
});

export!(Java_dz_kwadro_ferrodeck_Native_show(env, id: jint) {
    *ACTIVE.lock().unwrap() = SESSIONS.lock().unwrap().iter().find(|(i, _)| *i == id).map(|(_, s)| s.clone());
    if let (Some(s), Some((p, _, w, h))) = (active(), SCREEN.lock().unwrap().as_ref()) { s.resize(grid(p, *w, *h)); }
    // Always: a frame asked for while the terminal was hidden may never have been drawn.
    notify(true);
});

export!(Java_dz_kwadro_ferrodeck_Native_close(env, id: jint) { SESSIONS.lock().unwrap().retain(|(i, _)| *i != id); });

export!(Java_dz_kwadro_ferrodeck_Native_exited(env, id: jint) -> jboolean {
    SESSIONS.lock().unwrap().iter().find(|(i, _)| *i == id).is_none_or(|(_, s)| s.exited.load(Acquire)) as jboolean
});

export!(Java_dz_kwadro_ferrodeck_Native_title(env, id: jint) -> jstring {
    let title = SESSIONS.lock().unwrap().iter().find(|(i, _)| *i == id).map(|(_, s)| s.title.lock().unwrap().clone());
    java(&env, &title.unwrap_or_default())
});

export!(Java_dz_kwadro_ferrodeck_Native_type(env, s: JString<'a>, ctrl: jboolean, alt: jboolean) {
    let s = text(&mut env, &s);
    if let Some(a) = active() { a.write(encode_text(&s, ctrl != 0, alt != 0)); }
});

export!(Java_dz_kwadro_ferrodeck_Native_paste(env, s: JString<'a>) {
    let s = text(&mut env, &s);
    if let Some(a) = active() { a.paste(&s); }
});

export!(Java_dz_kwadro_ferrodeck_Native_key(env, key: jint, ctrl: jboolean, alt: jboolean, shift: jboolean) -> jboolean {
    active().is_some_and(|a| a.key(key, ctrl != 0, alt != 0, shift != 0)) as jboolean
});

fn cell(x: f32, y: f32) -> Option<(usize, usize, f32)> {
    let screen = SCREEN.lock().unwrap();
    let (p, ..) = screen.as_ref()?;
    Some(((x.max(0.0) / p.cell_w) as usize, (y.max(0.0) / p.cell_h) as usize, p.cell_h))
}

export!(Java_dz_kwadro_ferrodeck_Native_scroll(env, dy: jfloat, x: jfloat, y: jfloat) -> jboolean {
    let (Some(a), Some((col, row, h))) = (active(), cell(x, y)) else { return 0 };
    let more = a.scroll(dy, h, col, row);
    wake();
    more as jboolean
});

export!(Java_dz_kwadro_ferrodeck_Native_select(env, x: jfloat, y: jfloat, start: jboolean) {
    if let (Some(a), Some((col, row, _))) = (active(), cell(x, y)) {
        if start != 0 { a.select(col, row) } else { a.select_to(col, row) }
        wake();
    }
});

export!(Java_dz_kwadro_ferrodeck_Native_takeSelection(env) -> jstring {
    let s = active().and_then(|a| a.take_selection());
    wake();
    s.map_or(std::ptr::null_mut(), |s| java(&env, &s))
});

// Ways out of the last failed command, one per line: a letter for the kind, then the text.
export!(Java_dz_kwadro_ferrodeck_Native_offers(env, ubuntu: jboolean) -> jstring {
    let Some(a) = active() else { return java(&env, "") };
    if let Some(f) = a.failure.lock().unwrap().take() {
        let (a, now) = (a.clone(), a.entered.load(Acquire));
        // Reading every program name takes a moment, so never on the thread that draws the buttons.
        std::thread::spawn(move || {
            let found = fix::offers(&f, &fix::Place { files: &app().files, lib: &app().lib, ubuntu: ubuntu != 0 });
            if a.entered.load(Acquire) == now {
                *a.offers.lock().unwrap() = found;
                notify(true);
            }
        });
    }
    let line = |(kind, text): &fix::Offer| {
        let kind = match kind { fix::Kind::Type => 't', fix::Kind::Ubuntu => 'u', fix::Kind::Claude => 'c' };
        // Only the Claude question has line breaks, and it is fetched whole by takeOffer.
        format!("{kind}{}", text.lines().next().unwrap_or_default())
    };
    let all = a.offers.lock().unwrap().iter().map(line).collect::<Vec<_>>().join("\n");
    java(&env, &all)
});

// The whole text of one offer; the bar is done after that. A fix goes to the prompt here, without Enter.
export!(Java_dz_kwadro_ferrodeck_Native_takeOffer(env, index: jint) -> jstring {
    let Some(a) = active() else { return java(&env, "") };
    let offer = { let mut all = a.offers.lock().unwrap(); let o = all.get(index as usize).cloned(); all.clear(); o };
    let Some((kind, text)) = offer else { return java(&env, "") };
    if kind == fix::Kind::Type { a.write(format!("\x15{text}").into_bytes()); }
    wake();
    java(&env, &if kind == fix::Kind::Ubuntu { fix::at_prompt(&text) } else { text })
});

// Text a program put on the clipboard (OSC 52), once.
export!(Java_dz_kwadro_ferrodeck_Native_takeClipboard(env) -> jstring {
    active().and_then(|a| a.clipboard.lock().unwrap().take()).map_or(std::ptr::null_mut(), |s| java(&env, &s))
});

export!(Java_dz_kwadro_ferrodeck_Native_answer(env, id: jint, allowed: jboolean) { bridge::answer(id, allowed != 0) });

export!(Java_dz_kwadro_ferrodeck_Native_surfaceCreated(env, px: jfloat) -> jstring {
    let gpu = Gpu::new();
    let error = gpu.as_ref().err().cloned().unwrap_or_default();
    let mut screen = SCREEN.lock().unwrap();
    let (mut painter, w, h) = match screen.take() {
        Some((p, _, w, h)) => (p, w, h),
        None => (Painter::new(include_bytes!("../../app/src/main/assets/JetBrainsMono-Regular.ttf"), px), 1, 1),
    };
    painter.reset_atlas();
    *screen = Some((painter, gpu.ok(), w, h));
    java(&env, &error)
});

export!(Java_dz_kwadro_ferrodeck_Native_surfaceChanged(env, width: jint, height: jint) {
    if let Some((p, gpu, w, h)) = SCREEN.lock().unwrap().as_mut() {
        (*w, *h) = (width, height);
        if let Some(gpu) = gpu { gpu.resize(width, height); }
        if let Some(a) = active() { a.resize(grid(p, width, height)); }
    }
});

export!(Java_dz_kwadro_ferrodeck_Native_textSize(env, px: jfloat) {
    if let Some((p, _, w, h)) = SCREEN.lock().unwrap().as_mut() {
        p.set_size(px);
        if let Some(a) = active() { a.resize(grid(p, *w, *h)); }
    }
    wake();
});

export!(Java_dz_kwadro_ferrodeck_Native_draw(env) {
    // Cleared first: anything that changes while drawing asks for another frame.
    DIRTY.store(false, Release);
    if let Some((painter, Some(gpu), ..)) = SCREEN.lock().unwrap().as_mut() {
        match active() { Some(a) => painter.paint(&a), None => painter.quads.clear() }
        gpu.draw(painter);
    }
});
