//! Downloads, checks and unpacks Ubuntu, and builds the commands that start a terminal.
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::{fs, fs::File};

// shortcut: a fixed release, update the URL and checksum together when Ubuntu replaces the image
const URL: &str = "https://cdimage.ubuntu.com/ubuntu-base/releases/24.04/release/ubuntu-base-24.04.5-base-arm64.tar.gz";
const SHA256: &str = "a91d5a93010193712d346d761372b7c9db6dfcf093893161c64ca107f05914f2";

const PROFILE: &str = r#"# Written by Ferrodeck.
if [ -n "$BASH_VERSION" ]; then
  __fd_prompt() {
    local s=$?
    PS1='\n\[\e[38;2;81;212;143m\]\w\[\e[0m\]'
    # The app reads this to offer a fix. Ctrl+C and Ctrl+Z are not failures.
    case $s in 0|130|131|137|143|146|148) ;; *) printf '\033]2;pd-failed|%s|%s\007' "$s" "$PWD";; esac
    [ $s = 0 ] || PS1+=" \[\e[38;2;155;165;176m\]exit\[\e[48;2;36;44;53m\] $s \[\e[0m\]"
    # Always $, also as root: fix.rs finds the command by it.
    PS1+='\n$ '
  }
  PROMPT_COMMAND=__fd_prompt
fi
"#;

/// Bytes read so far and the total, for the progress bar.
pub static DONE: AtomicU64 = AtomicU64::new(0);
pub static TOTAL: AtomicU64 = AtomicU64::new(0);

struct Counted<R>(R);
impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(buf)?;
        DONE.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}

pub fn is_ready(files: &Path) -> bool {
    files.join("ubuntu/etc/ferrodeck").exists()
}

fn download(to: &Path) -> io::Result<()> {
    let mut response = ureq::get(URL).call().map_err(io::Error::other)?;
    let total = response.body().content_length().unwrap_or(0);
    DONE.store(0, Relaxed);
    TOTAL.store(total, Relaxed);
    let mut body = Counted(response.body_mut().with_config().limit(1 << 30).reader());
    let (mut file, mut hash, mut buf) = (File::create(to)?, Sha256::new(), vec![0; 1 << 16]);
    loop {
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        file.write_all(&buf[..n])?;
    }
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != SHA256 {
        fs::remove_file(to)?;
        return Err(io::Error::other("The download did not match its checksum. Try again."));
    }
    Ok(())
}

pub fn unpack(archive: &Path, root: &Path) -> io::Result<()> {
    DONE.store(0, Relaxed);
    TOTAL.store(archive.metadata()?.len(), Relaxed);
    unpack_from(flate2::read::GzDecoder::new(Counted(io::BufReader::new(File::open(archive)?))), root)
}

pub const MOVE_PORT: u16 = 8455;

/// Receives Ubuntu from another Pocket Dev on this phone (src/bin/send_ubuntu.rs runs there).
/// Needs no root: each app only touches its own files. The code proves the user started both ends.
pub fn receive(files: &Path, lib: &Path, code: &str, port: u16) -> io::Result<()> {
    let (new, now, before) = (files.join("ubuntu.moving"), files.join("ubuntu"), files.join("ubuntu.before-move"));
    if before.exists() {
        return Err(io::Error::other("Ubuntu was already moved here once."));
    }
    if new.exists() {
        fs::remove_dir_all(&new)?;
    }
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port))
        .map_err(|_| io::Error::other("The old app is not sending yet. Start it there first."))?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(120)))?;
    writeln!(stream, "{code}")?;
    let mut size = [0; 8];
    stream.read_exact(&mut size).map_err(|_| io::Error::other("That code is not right."))?;
    let size = u64::from_be_bytes(size);
    let free = free_space(files)?;
    // 2 GB stay free: Android misbehaves on a full phone.
    if free < size + 2_000_000_000 {
        return Err(io::Error::other(format!("Not enough space: {} GB needed, {} GB free.", size / 1_000_000_000 + 3, free / 1_000_000_000)));
    }
    DONE.store(0, Relaxed);
    TOTAL.store(size, Relaxed);
    fs::create_dir_all(&new)?;
    unpack_from(Counted(io::BufReader::with_capacity(1 << 20, stream)), &new)?;
    // Written last by the sender: without it the stream was cut short.
    if !new.join("etc/pocketdev-complete").exists() {
        return Err(io::Error::other("The move stopped early. Nothing was changed. Try again."));
    }
    for folder in ["proc", "sys", "dev", "run", "tmp", "root/projects", "root/setup"] {
        fs::create_dir_all(new.join(folder))?;
    }
    let write = |path: &str, text: &str| fs::remove_file(new.join(path)).or(Ok::<_, io::Error>(())).and_then(|_| fs::write(new.join(path), text));
    refresh(&new, lib)?;
    write("etc/ferrodeck", env!("CARGO_PKG_VERSION"))?;
    if now.exists() {
        fs::rename(&now, &before)?;
    }
    fs::rename(&new, &now)
}

fn free_space(path: &Path) -> io::Result<u64> {
    let path = std::ffi::CString::new(path.as_os_str().as_encoded_bytes())?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut s) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(s.f_bavail as u64 * s.f_frsize as u64)
}

fn unpack_from(input: impl Read, root: &Path) -> io::Result<()> {
    let mut tar = tar::Archive::new(input);
    let mut folders = Vec::new();
    for entry in tar.entries()? {
        let mut entry = entry?;
        let kind = entry.header().entry_type();
        let path = entry.path()?.into_owned();
        if kind.is_character_special() || kind.is_block_special() || kind.is_fifo() {
            continue; // an app may not create devices; the real /dev is mounted over it
        }
        if kind.is_dir() {
            // Set last: a folder without write permission would refuse its own files.
            folders.push((root.join(&path), entry.header().mode()?));
        }
        if kind.is_hard_link() {
            // Android does not allow hard links in app storage. unpack_in keeps names inside root,
            // so the same rule is applied here by refusing any name that climbs out.
            let from = entry.link_name()?.ok_or(io::ErrorKind::InvalidData)?.into_owned();
            if [&from, &path].iter().any(|p| p.components().any(|c| c == std::path::Component::ParentDir)) {
                return Err(io::Error::other("Unsafe path in the Ubuntu archive."));
            }
            let (from, to) = (root.join(from), root.join(path));
            match fs::read_link(&from) {
                Ok(target) => symlink(target, to)?,
                Err(_) => fs::copy(from, to).map(drop)?,
            }
            continue;
        }
        if !entry.unpack_in(root)? {
            return Err(io::Error::other("Unsafe path in the Ubuntu archive."));
        }
    }
    for (path, mode) in folders {
        fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o700))?;
    }
    Ok(())
}

fn configure(root: &Path, lib: &Path) -> io::Result<()> {
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap())?;
        let _ = fs::remove_file(&path); // resolv.conf is a link to a file that does not exist here
        fs::write(path, text)
    };
    write("etc/resolv.conf", "nameserver 1.1.1.1\nnameserver 8.8.8.8\n")?;
    write("etc/hosts", "127.0.0.1 localhost\n::1 localhost\n")?;
    write("etc/hostname", "ferrodeck\n")?;
    // apt normally drops to its own user, which proot can only pretend to do.
    write("etc/apt/apt.conf.d/99ferrodeck", "APT::Sandbox::User \"root\";\n")?;
    write("root/.hushlogin", "")?;
    fs::create_dir_all(root.join("root/projects"))?;
    refresh(root, lib)?;
    write("etc/ferrodeck", env!("CARGO_PKG_VERSION"))
}

/// The commands the app adds to Ubuntu, replaced on every start so an app update reaches it.
pub fn refresh(root: &Path, lib: &Path) -> io::Result<()> {
    fs::create_dir_all(root.join("root/.pocket"))?;
    fs::create_dir_all(root.join("root/setup/downloads"))?;
    // One program behind two names: see src/bin/pocket.rs.
    for (name, program) in [("phone", "libphone.so"), ("pocket-start", "libpocket.so"), ("kit", "libpocket.so")] {
        let to = root.join("usr/local/bin").join(name);
        let _ = fs::remove_file(&to);
        fs::copy(lib.join(program), &to)?;
        fs::set_permissions(to, fs::Permissions::from_mode(0o755))?;
    }
    fs::write(root.join("etc/profile.d/ferrodeck.sh"), PROFILE)?;
    // Last in .bashrc, so the prompt also reports failures in an Ubuntu that came from another app.
    let bashrc = root.join("root/.bashrc");
    let mut text = fs::read_to_string(&bashrc).unwrap_or_default();
    if !text.contains("profile.d/ferrodeck.sh") {
        text.push_str("\n. /etc/profile.d/ferrodeck.sh\n");
        fs::write(bashrc, text)?;
    }
    Ok(())
}

pub fn install(files: &Path, lib: &Path) -> io::Result<()> {
    let (archive, new) = (files.join("ubuntu.tar.gz"), files.join("ubuntu.new"));
    download(&archive)?;
    if new.exists() {
        fs::remove_dir_all(&new)?;
    }
    fs::create_dir_all(&new)?;
    unpack(&archive, &new)?;
    configure(&new, lib)?;
    // Renamed only when complete, so a killed app never leaves a half-made Ubuntu behind.
    fs::rename(&new, files.join("ubuntu"))?;
    fs::remove_file(archive)
}

pub struct Launch {
    pub argv: Vec<String>,
    pub env: Vec<String>,
    pub cwd: String,
}

fn tz() -> String {
    std::env::var("TZ").unwrap_or("UTC".into())
}

/// `command` runs first; an empty one opens a plain shell.
pub fn ubuntu(files: &Path, cache: &Path, lib: &Path, command: &str) -> io::Result<Launch> {
    let (f, l) = (files.display(), lib.display());
    fs::create_dir_all(files.join("shm"))?;
    fs::create_dir_all(files.join("run"))?;
    // Visible in the phone's file manager. Without the storage permission these stay private.
    let mut shared = Vec::new();
    for (name, to) in [("Claude Projects", "projects"), ("Claude Setup", "setup")] {
        let from = format!("/storage/emulated/0/{name}");
        if fs::create_dir_all(&from).is_ok() && fs::read_dir(&from).is_ok() {
            shared.push(format!("--bind={from}:/root/{to}"));
        }
    }
    if !shared.is_empty() {
        shared.push("--bind=/storage/emulated/0:/sdcard".into());
        fs::create_dir_all(files.join("ubuntu/root/.claude"))?;
        for name in ["CLAUDE.md", "skills"] {
            let from = format!("/storage/emulated/0/Claude Setup/{name}");
            if Path::new(&from).exists() {
                shared.push(format!("--bind={from}:/root/.claude/{name}"));
            }
        }
    }
    shared.extend(hidden_proc(files)?);
    let argv = [
        format!("{l}/libproot.so"),
        "--kill-on-exit".into(),
        "--link2symlink".into(),
        "--sysvipc".into(),
        "-0".into(),
        "-L".into(),
        format!("--rootfs={f}/ubuntu"),
        "--cwd=/root/projects".into(),
        "--bind=/dev".into(),
        "--bind=/proc".into(),
        "--bind=/sys".into(),
        "--bind=/dev/urandom:/dev/random".into(),
        format!("--bind={f}/shm:/dev/shm"),
        format!("--bind={f}/run:/run"),
        "/usr/bin/env".into(),
        "-i".into(),
        "HOME=/root".into(),
        "USER=root".into(),
        "SHELL=/bin/bash".into(),
        "TERM=xterm-256color".into(),
        "COLORTERM=truecolor".into(),
        "LANG=C.UTF-8".into(),
        "TMPDIR=/tmp".into(),
        format!("TZ={}", tz()),
        "FERRODECK_SOCK=/run/ferrodeck.sock".into(),
        "PATH=/root/.local/bin:/root/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into(),
        "DISABLE_AUTOUPDATER=1".into(),
        "ANDROID_HOME=/opt/android-sdk".into(),
        "PHONE_NAME=Pocket Dev".into(),
        "/bin/bash".into(),
        "-l".into(),
    ];
    let mut argv = argv.to_vec();
    let at = argv.iter().position(|a| a == "/usr/bin/env").unwrap_or(1);
    argv.splice(at..at, shared);
    if !command.is_empty() {
        argv.extend(["-c".into(), command.into()]);
    }
    let env = vec![
        format!("PROOT_TMP_DIR={}", cache.display()),
        format!("PROOT_LOADER={l}/libproot_loader.so"),
        format!("PROOT_LOADER_32={l}/libproot_loader32.so"),
        format!("PROOT_L2S_DIR={f}/ubuntu/.l2s"),
    ];
    fs::create_dir_all(files.join("ubuntu/.l2s"))?;
    Ok(Launch { argv, env, cwd: f.to_string() })
}

/// Android hides these from apps, and programs such as Node and htop fail without them.
fn hidden_proc(files: &Path) -> io::Result<Vec<String>> {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut stat = "cpu  100 0 100 10000 0 0 0 0 0 0\n".to_string();
    for i in 0..cores {
        stat += &format!("cpu{i} 100 0 100 10000 0 0 0 0 0 0\n");
    }
    stat += "intr 0\nctxt 0\nbtime 1700000000\nprocesses 100\nprocs_running 1\nprocs_blocked 0\n";
    let all = [
        ("stat", stat.as_str()),
        ("loadavg", "0.10 0.10 0.10 1/100 1000\n"),
        ("uptime", "3600.00 7200.00\n"),
        ("vmstat", "nr_free_pages 100000\n"),
    ];
    let folder = files.join("proc");
    fs::create_dir_all(&folder)?;
    let mut binds = Vec::new();
    for (name, text) in all {
        if fs::read(format!("/proc/{name}")).is_err() {
            fs::write(folder.join(name), text)?;
            binds.push(format!("--bind={}/{name}:/proc/{name}", folder.display()));
        }
    }
    Ok(binds)
}

/// Rust tools compiled for Android, run directly by the phone's kernel.
/// Android only lets an app run programs from its own library folder, so names link there.
pub fn native(files: &Path, cache: &Path, lib: &Path) -> io::Result<Launch> {
    let (bin, home) = (files.join("bin"), files.join("home"));
    fs::create_dir_all(&bin)?;
    fs::create_dir_all(&home)?;
    let link = |name: &str, target: &str| -> io::Result<()> {
        let (to, target): (PathBuf, PathBuf) = (bin.join(name), lib.join(target));
        if fs::read_link(&to).ok().as_ref() != Some(&target) {
            let _ = fs::remove_file(&to);
            symlink(target, to)?;
        }
        Ok(())
    };
    for (name, target) in [("rg", "librg.so"), ("fd", "libfd.so"), ("brush", "libbrush.so"), ("phone", "libphone.so")] {
        link(name, target)?;
    }
    for name in ["pay-respects", "sd", "zoxide", "jaq", "eza", "dust", "bat", "xh", "btm"] {
        if lib.join(format!("lib{name}.so")).exists() {
            link(name, &format!("lib{name}.so"))?;
        }
    }
    let list = std::process::Command::new(lib.join("libcoreutils.so")).arg("--list").output()?;
    for name in String::from_utf8_lossy(&list.stdout).split_whitespace().filter(|n| *n != "[" && !n.contains('/')) {
        link(name, "libcoreutils.so")?;
    }
    fs::write(home.join(".bashrc"), PROFILE)?;
    let env = vec![
        format!("HOME={}", home.display()),
        format!("TMPDIR={}", cache.display()),
        format!("PATH={}:/system/bin", bin.display()),
        "SHELL=brush".into(),
        "TERM=xterm-256color".into(),
        "COLORTERM=truecolor".into(),
        "LANG=C.UTF-8".into(),
        "ANDROID_ROOT=/system".into(),
        "ANDROID_DATA=/data".into(),
        format!("TZ={}", tz()),
        format!("FERRODECK_SOCK={}/run/ferrodeck.sock", files.display()),
    ];
    Ok(Launch { argv: vec![lib.join("libbrush.so").display().to_string(), "--enable-highlighting".into()], env, cwd: home.display().to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_ubuntu_from_the_old_app() {
        use std::net::TcpListener;
        let dir = std::env::temp_dir().join(format!("move-{}", std::process::id()));
        let (old, files, lib) = (dir.join("old"), dir.join("files"), dir.join("lib"));
        for d in ["etc/profile.d", "usr/local/bin", "root/.claude", "root/projects/big", "proc/1", "closed"] {
            fs::create_dir_all(old.join(d)).unwrap();
        }
        fs::create_dir_all(files.join("ubuntu/etc")).unwrap();
        fs::create_dir_all(&lib).unwrap();
        fs::write(lib.join("libphone.so"), "x").unwrap();
        fs::write(lib.join("libpocket.so"), "x").unwrap();
        fs::write(old.join("root/.claude/history.jsonl"), "kept").unwrap();
        fs::write(old.join("root/projects/big/shared"), "x").unwrap();
        fs::write(old.join("closed/file"), "in").unwrap();
        fs::write(old.join("root").join("n".repeat(180)), "long").unwrap();
        symlink("/etc/alternatives/vi", old.join("usr/vi")).unwrap();
        fs::hard_link(old.join("closed/file"), old.join("usr/twin")).unwrap();
        fs::hard_link(old.join("usr/vi"), old.join("usr/vi2")).unwrap();
        fs::set_permissions(old.join("closed"), fs::Permissions::from_mode(0o555)).unwrap();
        let start = |code: &'static str, root: String, size: u64| {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = server.local_addr().unwrap().port();
            (port, std::thread::spawn(move || crate::send::send(server, &root, size, code)))
        };
        let root = old.display().to_string();

        let (port, sender) = start("12345678", root.clone(), 1 << 60);
        assert!(receive(&files, &lib, "00000000", port).unwrap_err().to_string().contains("not right"));
        assert!(receive(&files, &lib, "12345678", port).unwrap_err().to_string().contains("space"));
        let _ = sender.join();
        assert!(!files.join("ubuntu.before-move").exists());

        // A sender that dies half way must leave the present Ubuntu alone.
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let dying = std::thread::spawn(move || server.accept().unwrap().0.write_all(&[0; 8 + 1024]).unwrap());
        assert!(receive(&files, &lib, "1", port).is_err());
        dying.join().unwrap();
        assert!(files.join("ubuntu/etc").exists() && !files.join("ubuntu.before-move").exists());

        let (port, sender) = start("12345678", root, crate::send::size(&old.display().to_string()));
        receive(&files, &lib, "12345678", port).unwrap();
        sender.join().unwrap().unwrap();
        let new = files.join("ubuntu");
        assert_eq!(fs::read_to_string(new.join("root/.claude/history.jsonl")).unwrap(), "kept");
        assert_eq!(fs::read_to_string(new.join("usr/twin")).unwrap(), "in");
        assert_eq!(fs::read_link(new.join("usr/vi2")).unwrap(), Path::new("/etc/alternatives/vi"));
        assert!(new.join("root").join("n".repeat(180)).exists());
        assert!(!new.join("proc/1").exists() && !new.join("root/projects/big").exists());
        assert!(is_ready(&files) && files.join("ubuntu.before-move").exists());
        fs::set_permissions(old.join("closed"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unpacks_links_and_refuses_to_leave_the_folder() {
        let dir = std::env::temp_dir().join(format!("ferrodeck-{}", std::process::id()));
        fs::create_dir_all(dir.join("root")).unwrap();
        let make = |name: &str, target: &str| {
            let gz = flate2::write::GzEncoder::new(File::create(dir.join("a.tgz")).unwrap(), Default::default());
            let mut tar = tar::Builder::new(gz);
            let mut h = tar::Header::new_gnu();
            h.set_size(2);
            h.set_mode(0o755);
            tar.append_data(&mut h, "tool", &b"hi"[..]).unwrap();
            let mut h = tar::Header::new_gnu();
            h.set_entry_type(tar::EntryType::Link);
            h.set_size(0);
            // Written raw: the builder itself refuses unsafe names.
            h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
            h.as_old_mut().linkname[..target.len()].copy_from_slice(target.as_bytes());
            h.set_cksum();
            tar.append(&h, io::empty()).unwrap();
            tar.into_inner().unwrap().finish().unwrap();
        };
        make("same", "tool");
        unpack(&dir.join("a.tgz"), &dir.join("root")).unwrap();
        assert_eq!(fs::read(dir.join("root/same")).unwrap(), b"hi");
        make("../escaped", "tool");
        assert!(unpack(&dir.join("a.tgz"), &dir.join("root")).is_err());
        assert!(!dir.join("escaped").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
