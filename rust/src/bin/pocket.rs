//! Runs inside Ubuntu under two names. `kit <names>` installs developer tools.
//! `pocket-start` gets Claude Code ready, then keeps this phone connected to the Claude app; `pocket-start chat` opens a chat.
use std::error::Error;
use std::fs::{self, File};
use std::os::unix::{fs::symlink, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::{exit, Command, Stdio};
use std::time::{Duration, Instant};

type Done<T = ()> = Result<T, Box<dyn Error>>;

const DOWNLOADS: &str = "/root/setup/downloads";
const SKILLS: &str = "/root/setup/skills";
const WORK: &str = "/tmp/pocketkit";
const SDK: &str = "/opt/android-sdk";
const TOOLS: &str = "/opt/android-sdk/build-tools/35.0.0";
const NDK: &str = "/opt/android-sdk/ndk/31.0.16996043";
const RUSTUP: &str = "https://static.rust-lang.org/rustup/dist/aarch64-unknown-linux-gnu/rustup-init";
const NAMES: &str = "android python node cpp rust java popular native flutter skills sculta zword";
/// First install only. Bun 1.5.0 in later versions could crash under proot (bun issue 50912). The user's own updates are kept.
const CLAUDE: &str = "2.1.346";
const RELEASES: &str = "https://downloads.claude.ai/claude-code-releases";

fn run(line: &[&str]) -> Done {
    let status = Command::new(line[0]).args(&line[1..]).env("DEBIAN_FRONTEND", "noninteractive").status().map_err(|e| format!("{}: {e}", line[0]))?;
    status.success().then_some(()).ok_or_else(|| format!("{} did not finish", line[0]).into())
}

/// What a program prints, or nothing if it fails.
fn ask(line: &[&str]) -> String {
    let out = Command::new(line[0]).args(&line[1..]).stderr(Stdio::null()).output();
    out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

fn apt(packages: &str) -> Done {
    let mut line = vec!["apt-get", "install", "-y", "--no-install-recommends"];
    line.extend(packages.split_whitespace());
    run(&line)
}

fn link(target: impl AsRef<Path>, to: &str) -> Done {
    let _ = fs::remove_file(to);
    Ok(symlink(target, to)?)
}

fn sum(file: &str) -> String {
    ask(&["sha256sum", file]).split_whitespace().next().unwrap_or_default().into()
}

/// Kept in Claude Setup/downloads, so a reinstall does not use mobile data again.
fn download(url: &str, name: &str) -> Done<String> {
    run(&["aria2c", "-c", "-x8", "-s8", "--console-log-level=warn", "--summary-interval=0", "-d", DOWNLOADS, "-o", name, url])?;
    Ok(format!("{DOWNLOADS}/{name}"))
}

fn fetch(url: &str, sha256: &str, name: &str) -> Done<String> {
    let file = download(url, name)?;
    if sum(&file) != sha256 {
        fs::rename(&file, format!("{file}.bad"))?;
        return Err(format!("Checksum did not match: {name}. Run kit again.").into());
    }
    Ok(file)
}

fn unzip(file: &str, to: &str) -> Done {
    run(&["unzip", "-q", "-o", file, "-d", to])
}

/// The archives hold one folder whose name changes with the version.
fn unzip_as(file: &str, to: &str) -> Done {
    let dir = format!("{WORK}/unpack");
    let _ = fs::remove_dir_all(&dir);
    unzip(file, &dir)?;
    let inner = fs::read_dir(&dir)?.next().ok_or("empty archive")??.path();
    let _ = fs::remove_dir_all(to);
    fs::create_dir_all(Path::new(to).parent().unwrap())?;
    run(&["mv", &inner.display().to_string(), to])
}

/// Drops the lines that start with one of `old`, then adds `new` at the end.
fn replace_lines(text: &str, old: &[&str], new: &str) -> String {
    let mut out: String = text.lines().filter(|l| !old.iter().any(|o| l.starts_with(o))).map(|l| format!("{l}\n")).collect();
    out.push_str(new);
    out.push('\n');
    out
}

fn edit(path: &str, old: &[&str], new: &str) -> Done {
    let text = match fs::read_to_string(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{path}: {e}").into()),
        text => text.unwrap_or_default(),
    };
    fs::create_dir_all(Path::new(path).parent().unwrap())?;
    Ok(fs::write(path, replace_lines(&text, old, new))?)
}

fn copy_skill(from: &str, name: &str) -> Done {
    let to = format!("{SKILLS}/{name}");
    if !Path::new(&to).exists() {
        run(&["cp", "-r", from, &to])?;
    }
    Ok(())
}

fn add_mcp(name: &str, command: &[&str]) -> Done {
    ask(&["claude", "mcp", "remove", "-s", "user", name]);
    let mut line = vec!["claude", "mcp", "add", "-s", "user", name, "--"];
    line.extend(command);
    run(&line)
}

fn basics() -> Done {
    let marker = Path::new("/root/.pocket/tools");
    if !marker.exists() {
        say("Installing basic tools, about 5 minutes, first time only");
        run(&["dpkg", "--configure", "-a"])?;
        run(&["apt-get", "update"])?;
        apt("ca-certificates curl git aria2 zstd nano less unzip procps")?;
        run(&["apt-get", "clean"])?;
        fs::write(marker, "")?;
    }
    Ok(())
}

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let path = e.path();
        if path.is_dir() { find(&path, name) } else { (e.file_name() == *name).then_some(path) }
    })
}

fn install(kit: &str) -> Done {
    match kit {
        "python" => apt("python3 python3-pip python3-venv"),
        "node" => apt("nodejs npm"),
        "cpp" => apt("build-essential cmake ninja-build"),
        "rust" => apt("rustc cargo gcc libc6-dev"),
        "java" => apt("openjdk-17-jdk-headless"),
        "popular" => {
            apt("gh ripgrep fd-find jq sqlite3 tmux ffmpeg imagemagick htop tree zip rsync openssh-client file xz-utils micro shellcheck")?;
            link("/usr/bin/fdfind", "/usr/local/bin/fd")
        }
        "android" => {
            apt("openjdk-17-jdk-headless unzip")?;
            let gradle = fetch("https://services.gradle.org/distributions/gradle-8.10.2-bin.zip", "31c55713e40233a8303827ceb42ca48a47267a0ad4bab9177123121e71524c26", "gradle.zip")?;
            let platform = fetch("https://dl.google.com/android/repository/platform-35_r02.zip", "0988cacad01b38a18a47bac14a0695f246bc76c1b06c0eeb8eb0dc825ab0c8e0", "plat.zip")?;
            let tools = fetch("https://dl.google.com/android/repository/build-tools_r35_linux.zip", "bd3a4966912eb8b30ed0d00b0cda6b6543b949d5ffe00bea54c04c81e1561d88", "bt.zip")?;
            let arm = fetch("https://github.com/lzhiyong/android-sdk-tools/releases/download/35.0.2/android-sdk-tools-static-aarch64.zip", "db1cea2c4454d5f9c5a802646b2d1cf560b4ee7badbe23e51ab8e1881bb50fc2", "arm.zip")?;
            println!("Unpacking");
            unzip_as(&gradle, "/opt/gradle-8.10.2")?;
            link("/opt/gradle-8.10.2/bin/gradle", "/usr/local/bin/gradle")?;
            unzip_as(&platform, &format!("{SDK}/platforms/android-35"))?;
            unzip_as(&tools, TOOLS)?;
            // Google's tools are for PCs: these replace them with ARM builds.
            unzip(&arm, &format!("{WORK}/arm"))?;
            for name in ["aapt", "aapt2", "aidl", "zipalign", "dexdump", "split-select"] {
                if let Some(from) = find(Path::new(&format!("{WORK}/arm")), name) {
                    run(&["install", "-m755", &from.display().to_string(), &format!("{TOOLS}/{name}")])?;
                }
            }
            fs::create_dir_all(format!("{SDK}/licenses"))?;
            fs::write(format!("{SDK}/licenses/android-sdk-license"), "\n24333f8a63b6825ea9c5514f83c2829b004d1fee\n")?;
            let settings = [
                &format!("android.aapt2FromMavenOverride={TOOLS}/aapt2") as &str, "org.gradle.jvmargs=-Xmx3g", "kotlin.daemon.jvmargs=-Xmx2g",
                "org.gradle.vfs.watch=false", "org.gradle.parallel=true", "org.gradle.caching=true", "org.gradle.daemon.idletimeout=900000",
            ];
            let keys = settings.map(|s| s.split('=').next().unwrap());
            edit("/root/.gradle/gradle.properties", &keys, &settings.join("\n"))?;
            run(&[&format!("{TOOLS}/aapt2"), "version"])
        }
        // C++ and Rust for Android. The ARM NDK is a beta from Google.
        "native" => {
            if !Path::new(TOOLS).join("aapt2").exists() {
                return Err("Install the Android kit first: kit android".into());
            }
            apt("cmake ninja-build unzip gcc libc6-dev")?;
            if !Path::new(NDK).join("source.properties").exists() {
                let ndk = fetch("https://dl.google.com/android/repository/android-ndk-r31-beta1-linux-arm64.zip", "5f11af4de8ab987d2f63ae485c3bc1fc0f90dffcc41716fe0ef70a6f581847f9", "ndk.zip")?;
                println!("Unpacking the NDK, 2 GB. This takes a few minutes.");
                unzip_as(&ndk, NDK)?;
                fs::remove_file(ndk)?;
            }
            // Android Gradle still looks for the PC folder name.
            link("linux-arm64", &format!("{NDK}/toolchains/llvm/prebuilt/linux-x86_64"))?;
            let init = format!("{WORK}/rustup-init");
            run(&["curl", "-fsSL", "-o", &init, RUSTUP])?;
            let want = ask(&["curl", "-fsSL", &format!("{RUSTUP}.sha256")]);
            if want.split_whitespace().next() != Some(&sum(&init)) {
                return Err("The Rust installer did not match its checksum. Run kit again.".into());
            }
            run(&["chmod", "+x", &init])?;
            run(&["env", "RUSTUP_INIT_SKIP_PATH_CHECK=yes", &init, "-y", "--no-modify-path", "--profile", "minimal", "-t", "aarch64-linux-android"])?;
            for name in ["cargo", "rustc", "rustup"] {
                link(format!("/root/.cargo/bin/{name}"), &format!("/usr/local/bin/{name}"))?;
            }
            let clang = format!("{NDK}/toolchains/llvm/prebuilt/linux-arm64/bin/aarch64-linux-android26-clang");
            let config = Path::new("/root/.cargo/config.toml");
            // The user may have added their own settings since.
            if !fs::read_to_string(config).unwrap_or_default().contains("[target.aarch64-linux-android]") {
                edit("/root/.cargo/config.toml", &[], &format!("[target.aarch64-linux-android]\nlinker = \"{clang}\""))?;
            }
            edit("/root/setup/CLAUDE.md", &["- Native code:", "The Android NDK has no ARM Linux version"],
                "- Native code: NDK 31.0.16996043 (Google beta, ARM) is in /opt/android-sdk/ndk. Set `ndkVersion = \"31.0.16996043\"` and abiFilters arm64-v8a. For CMake put `cmake.dir=/usr` in local.properties. For Rust use `cargo build --release --target aarch64-linux-android` and copy the .so to src/main/jniLibs/arm64-v8a.")?;
            fs::write(format!("{WORK}/t.c"), "int main(){return 0;}")?;
            run(&[&clang, &format!("{WORK}/t.c"), "-o", &format!("{WORK}/t.out")])?;
            println!("The NDK compiles on this phone.");
            Ok(())
        }
        // Google ships no ARM release compiler for Android, so only debug APKs can be built here.
        "flutter" => {
            if !Path::new(NDK).join("source.properties").exists() {
                return Err("Flutter needs C++ and Rust for Android first: kit native".into());
            }
            apt("xz-utils unzip zip git")?;
            if !Path::new("/opt/flutter/.git").exists() {
                run(&["git", "clone", "--depth", "1", "-b", "3.50.4", "https://github.com/flutter/flutter.git", "/opt/flutter"])?;
            }
            trust_shared_folders()?;
            for name in ["flutter", "dart"] {
                link(format!("/opt/flutter/bin/{name}"), &format!("/usr/local/bin/{name}"))?;
            }
            run(&["flutter", "config", "--no-analytics", "--android-sdk", SDK])?;
            edit("/root/setup/CLAUDE.md", &["- Flutter:"],
                "- Flutter: 3.50.4 in /opt/flutter, experimental here. Only `flutter build apk --debug --target-platform android-arm64` can work: Google has no ARM Linux gen_snapshot, so release and profile builds need a PC or GitHub Actions. In android/app/build.gradle(.kts) set ndkVersion to \"31.0.16996043\", and put cmake.dir=/usr in android/local.properties. The shared init.gradle moves build output to ~/build, so look for the APK there if flutter says it cannot find it. Prefer Kotlin unless the user asks for Flutter.")?;
            run(&["flutter", "--version"])
        }
        "skills" => {
            apt("xz-utils unzip git")?;
            let node = ask(&["node", "--version"]);
            if node.trim_start_matches('v').split('.').next().and_then(|v| v.parse().ok()).unwrap_or(0) < 22 {
                let file = fetch("https://nodejs.org/dist/v24.24.0/node-v24.24.0-linux-arm64.tar.xz", "1d72b6c0f94bed300f455af7a57c373b1b899cf6768c51176b336a200db5de31", "node.tar.xz")?;
                fs::create_dir_all("/opt/node")?;
                run(&["tar", "xJf", &file, "-C", "/opt/node", "--strip-components=1"])?;
                for name in ["node", "npm", "npx"] {
                    link(format!("/opt/node/bin/{name}"), &format!("/usr/local/bin/{name}"))?;
                }
            }
            let dir = format!("{WORK}/skills");
            run(&["git", "init", "-q", &dir])?;
            run(&["git", "-C", &dir, "fetch", "-q", "--depth", "1", "https://github.com/anthropics/skills", "719bc4d770751e89b8937629f83a2f87bcdef070"])?;
            run(&["git", "-C", &dir, "checkout", "-q", "FETCH_HEAD"])?;
            for name in ["frontend-design", "skill-creator", "mcp-builder", "webapp-testing", "web-artifacts-builder", "canvas-design", "theme-factory", "claude-api"] {
                copy_skill(&format!("{dir}/skills/{name}"), name)?;
            }
            // Only an Ubuntu that came from the old app has these.
            if Path::new("/root/.pocket/skills.zip").exists() {
                run(&["unzip", "-q", "-n", "/root/.pocket/skills.zip", "-d", SKILLS])?;
            }
            Ok(())
        }
        // 3D modelling engine, github.com/wrong-nebula/sculta v0.5.1
        "sculta" => {
            let file = fetch("https://github.com/wrong-nebula/sculta/releases/download/v0.5.1/sculta-linux-aarch64-musl.tar.gz", "0e2cc8826fbde80d574904ae45d0b5c75a0caa07cf60f386275ad9edf77e4a6f", "sculta.tar.gz")?;
            fs::create_dir_all("/opt/sculta")?;
            fs::create_dir_all(format!("{SKILLS}/sculta"))?;
            run(&["tar", "xzf", &file, "-C", "/opt/sculta"])?;
            for name in ["sculta", "sculta-mcp"] {
                link(format!("/opt/sculta/{name}"), &format!("/usr/local/bin/{name}"))?;
            }
            run(&["curl", "-fsSL", "-o", &format!("{SKILLS}/sculta/SKILL.md"), "https://raw.githubusercontent.com/wrong-nebula/sculta/6b63c235f32a2a57ebeb0b914f04cd6b4e669208/skills/sculta/SKILL.md"])?;
            add_mcp("sculta", &["/opt/sculta/sculta-mcp", "--root", "/root/projects"])?;
            run(&["sculta", "--version"])
        }
        // Decompiler, github.com/sai2fast/zword v0.2.6
        "zword" => {
            let file = fetch("https://github.com/sai2fast/zword/releases/download/v0.2.6/zword-v0.2.6-aarch64-unknown-linux-gnu.tar.gz", "8bc499c6cf1a6da8361a99dee3de49e0da7cf2b88da2596dd669e4e510357ea6", "zword.tar.gz")?;
            fs::create_dir_all("/opt/zword")?;
            fs::create_dir_all("/root/zword/store")?;
            run(&["tar", "xzf", &file, "-C", "/opt/zword", "--strip-components=1"])?;
            for name in ["zword", "zword-mcp"] {
                link(format!("/opt/zword/{name}"), &format!("/usr/local/bin/{name}"))?;
            }
            copy_skill("/opt/zword/skills/zword", "zword")?;
            add_mcp("zword", &["/opt/zword/zword-mcp", "--store", "/root/zword/store", "--import-root", "/root/projects", "--tools", "compact"])?;
            run(&["zword", "--version"])
        }
        _ => unreachable!("names are checked first"),
    }
}

fn kit(names: &[String]) -> Done {
    if names.is_empty() {
        return Err(format!("Usage: kit {NAMES}").into());
    }
    if let Some(wrong) = names.iter().find(|n| !NAMES.split(' ').any(|k| k == *n)) {
        return Err(format!("No kit called {wrong}. There are: {NAMES}").into());
    }
    let lock = File::create("/root/.pocket/kit.lock")?;
    if lock.try_lock().is_err() {
        println!("Another tool install is running. This one starts when it finishes.");
        lock.lock()?;
    }
    basics()?;
    let _ = fs::remove_dir_all(WORK);
    for dir in [WORK, DOWNLOADS, SKILLS] {
        fs::create_dir_all(dir)?;
    }
    run(&["apt-get", "update"])?;
    let result = names.iter().try_for_each(|n| install(n).map_err(|e| format!("{n}: {e}")));
    let _ = run(&["apt-get", "clean"]);
    let _ = fs::remove_dir_all(WORK);
    result?;
    println!("\nDone: {}", names.join(" "));
    Ok(())
}

fn say(text: &str) {
    println!("\n\x1b[1m{text}\x1b[0m");
}

fn trust_shared_folders() -> Done {
    // Files on shared storage belong to another user and have no executable bit.
    run(&["git", "config", "--global", "core.fileMode", "false"])?;
    run(&["git", "config", "--global", "--replace-all", "safe.directory", "*"])
}

/// Repeats a step until it works: a phone loses its connection often.
fn until_done(problem: &str, step: impl Fn() -> Done) {
    while let Err(e) = step() {
        println!("\n\x1b[33m{problem}\x1b[0m\n{e}\nPress Enter to try again. ");
        if std::io::stdin().read_line(&mut String::new()).unwrap_or(0) == 0 {
            exit(1);
        }
    }
}

/// The checksum for ARM Linux in the release manifest.
fn wanted(manifest: &str) -> Option<&str> {
    let part = manifest.split_once("\"linux-arm64\"")?.1.split('}').next()?;
    part.split('"').find(|s| s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()))
}

fn install_claude() -> Done {
    say(&format!("Downloading Claude Code {CLAUDE} (121 MB)"));
    let packed = download(&format!("{RELEASES}/{CLAUDE}/linux-arm64/claude.zst"), &format!("claude-{CLAUDE}.zst"))?;
    let manifest = ask(&["curl", "-fsSL", &format!("{RELEASES}/{CLAUDE}/manifest.json")]);
    let want = wanted(&manifest).ok_or("The checksum could not be downloaded.")?;
    fs::create_dir_all("/root/.pocket/dl")?;
    let program = "/root/.pocket/dl/claude-bin";
    let good = run(&["zstd", "-q", "-d", "-f", &packed, "-o", program]).is_ok() && sum(program) == want;
    let result = if good {
        run(&["chmod", "+x", program]).and_then(|_| run(&[program, "install", CLAUDE]))
    } else {
        fs::rename(&packed, format!("{packed}.bad"))?;
        Err("The download did not match its checksum.".into())
    };
    let _ = fs::remove_file(program);
    result
}

fn has_claude() -> bool {
    ask(&["claude", "--version"]).starts_with(|c: char| c.is_ascii_digit())
}

#[repr(C)]
struct PollFd { fd: i32, events: i16, revents: i16 }
extern "C" {
    fn poll(fds: *mut PollFd, n: std::ffi::c_ulong, ms: i32) -> i32;
    fn signal(number: i32, handler: extern "C" fn(i32)) -> usize;
}
extern "C" fn keep_going(_: i32) {}

fn enter_within(seconds: i32) -> bool {
    let mut stdin = PollFd { fd: 0, events: 1, revents: 0 };
    unsafe { poll(&mut stdin, 1, seconds * 1000) == 1 && std::io::stdin().read_line(&mut String::new()).is_ok() }
}

fn shell() -> Done {
    Err(Command::new("bash").arg("-l").exec().into())
}

/// Claude Code in the permission mode picked on the home screen, or in the user's own default.
fn claude(before: &[&str], mode: &str) -> Command {
    let mut c = Command::new("claude");
    if mode == "bypassPermissions" {
        // Claude Code refuses this mode for root, which everyone in this Ubuntu appears to be. It gets a normal user.
        c = Command::new("setpriv");
        c.args(["--reuid=1000", "--regid=1000", "--clear-groups", "claude"]);
    }
    c.args(before);
    if ["acceptEdits", "auto", "bypassPermissions", "plan"].contains(&mode) {
        c.args(["--permission-mode", mode]);
    }
    c
}

/// Adds `line` to an /etc/passwd or /etc/group text, unless its name or id is already there.
fn with_entry(text: &str, line: &str) -> Option<String> {
    let field = |l: &str, i: usize| l.split(':').nth(i).unwrap_or_default().to_string();
    if text.lines().any(|l| field(l, 0) == field(line, 0) || field(l, 2) == field(line, 2)) {
        return None;
    }
    let end = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
    Some(format!("{text}{end}{line}\n"))
}

/// The bypass user needs a name and home: without one, Java's user.home is "?" and Gradle fails.
fn add_user() -> Done {
    for (path, line) in [("/etc/passwd", "claude:x:1000:1000:Claude:/root:/bin/bash"), ("/etc/group", "claude:x:1000:")] {
        if let Some(text) = with_entry(&fs::read_to_string(path)?, line) {
            fs::write(path, text)?;
        }
    }
    Ok(())
}

fn start(chat: bool) -> Done {
    // Ctrl+C stops Claude, not this. A handler, because "ignore" would also apply to Claude.
    unsafe { signal(2, keep_going) };
    let mode = std::env::var("PM").unwrap_or_default();
    for dir in ["/root/projects", DOWNLOADS, "/root/.pocket"] {
        fs::create_dir_all(dir)?;
    }
    until_done("The tools did not install. Check your internet.", basics);
    trust_shared_folders()?;
    if mode == "bypassPermissions" {
        add_user()?;
    }
    if !has_claude() {
        until_done("Claude Code did not download.", install_claude);
    }
    std::env::set_current_dir("/root/projects")?;
    until_done("Sign-in did not finish.", || {
        if Command::new("claude").args(["auth", "status"]).stdout(Stdio::null()).stderr(Stdio::null()).status()?.success() {
            return Ok(());
        }
        say("Sign in to Claude. Your browser will open.");
        run(&["claude", "auth", "login"])
    });
    // Once, so that taking it out of Claude Code lasts. Claude works without it, so a failure only waits for the next start.
    let marker = Path::new("/root/.pocket/phone-mcp");
    if !marker.exists() && add_mcp("phone", &["/usr/local/bin/phone", "mcp"]).is_ok() {
        fs::write(marker, "")?;
    }
    if chat {
        let _ = claude(&[], &mode).status();
        return shell();
    }
    let name = std::env::var("PHONE_NAME").unwrap_or("Pocket Dev".into());
    let mut quick = 0;
    loop {
        let began = Instant::now();
        let _ = claude(&["remote-control", "--name", &name], &mode).status();
        quick = if began.elapsed() < Duration::from_secs(20) { quick + 1 } else { 0 };
        if quick == 3 {
            say("Claude Code stopped 3 times in a row. The reason is above. To try again, run: pocket-start");
            if ask(&["claude", "--version"]).split(' ').next() != Some(CLAUDE) {
                say(&format!("If it says Bun has crashed, go back to the older version: claude install {CLAUDE} && pocket-start"));
            }
            return shell();
        }
        say("Reconnecting in 5 seconds. Press Enter for a normal terminal instead.");
        if enter_within(5) {
            return shell();
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let name = Path::new(&args[0]).file_name().unwrap_or_default();
    let result = if name == "pocket-start" { start(args.get(1).is_some_and(|a| a == "chat")) } else { kit(&args[1..]) };
    if let Err(e) = result {
        eprintln!("{e}");
        exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_modes() {
        let line = |mode| {
            let c = claude(&[], mode);
            [c.get_program()].into_iter().chain(c.get_args()).map(|a| a.to_str().unwrap()).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(line("plan"), "claude --permission-mode plan");
        assert_eq!((line(""), line("anything; else")), ("claude".into(), "claude".into()));
        assert_eq!(line("bypassPermissions"), "setpriv --reuid=1000 --regid=1000 --clear-groups claude --permission-mode bypassPermissions");
    }

    #[test]
    fn bypass_user() {
        let line = "claude:x:1000:1000:Claude:/root:/bin/bash";
        let passwd = "root:x:0:0:root:/root:/bin/bash";
        let added = with_entry(passwd, line).unwrap();
        assert_eq!(added, format!("{passwd}\n{line}\n"));
        assert_eq!(with_entry(&added, line), None, "running twice changes nothing");
        assert_eq!(with_entry("ubuntu:x:1000:1000::/home/ubuntu:/bin/bash\n", line), None, "an existing uid 1000 is kept");
    }

    #[test]
    fn settings_and_manifest() {
        let before = "org.gradle.caching=false\nmine=1\n";
        let after = replace_lines(before, &["org.gradle.caching"], "org.gradle.caching=true");
        assert_eq!(after, "mine=1\norg.gradle.caching=true\n");
        assert_eq!(replace_lines(&after, &["org.gradle.caching"], "org.gradle.caching=true"), after, "running twice changes nothing");
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let manifest = format!(r#"{{"platforms":{{"linux-x64":{{"checksum":"{a}"}},"linux-arm64":{{"binary":"claude","checksum":"{b}","size":1}}}}}}"#);
        assert_eq!(wanted(&manifest), Some(b.as_str()));
        assert_eq!(wanted("not found"), None);
    }
}
