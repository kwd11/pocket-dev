//! Sends an Ubuntu folder to another Pocket Dev on this phone, through the phone's own loopback.
//! Files are only read. The receiver must know the code; three wrong codes end it.
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Mounts of the running system, and the shared folders both apps already see.
const SKIP: &[&str] = &["./proc", "./sys", "./dev", "./run", "./sdcard", "./storage", "./.l2s", "./root/projects", "./root/setup",
    "./root/.claude/CLAUDE.md", "./root/.claude/skills"];

fn skips() -> impl Iterator<Item = String> {
    SKIP.iter().map(|s| format!("--exclude={s}"))
}

/// Bytes to send, for the progress bar and the free space check.
pub fn size(root: &str) -> u64 {
    let out = Command::new("du").args(["-s", "-B1", "."]).args(skips()).current_dir(root).stderr(Stdio::null()).output();
    out.ok().and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().next()?.parse().ok()).unwrap_or(0)
}

fn knows(stream: &TcpStream, code: &str) -> bool {
    let mut line = String::new();
    stream.set_read_timeout(Some(Duration::from_secs(20))).is_ok()
        && BufReader::new(stream.take(64)).read_line(&mut line).is_ok()
        && line.trim() == code
}

pub fn send(server: TcpListener, root: &str, size: u64, code: &str) -> io::Result<()> {
    for _ in 0..3 {
        let (mut stream, _) = server.accept()?;
        if !knows(&stream, code) {
            continue;
        }
        drop(server);
        stream.write_all(&size.to_be_bytes())?;
        let extra = std::env::temp_dir().join(format!("send-ubuntu-{}", std::process::id()));
        std::fs::create_dir_all(extra.join("etc"))?;
        std::fs::write(extra.join("etc/pocketdev-complete"), "")?;
        let socket: std::os::fd::OwnedFd = stream.into();
        // The marker goes last, so the receiver knows the stream was not cut short.
        let status = Command::new("tar")
            .args(["-c", "--ignore-failed-read", "--warning=no-file-changed", "--warning=no-file-removed", "--warning=no-file-ignored", "--anchored"])
            .args(skips())
            .args(["-C", root, "."]).arg("-C").arg(&extra).arg("./etc/pocketdev-complete")
            .stdout(socket)
            .status();
        std::fs::remove_dir_all(extra)?;
        // 1 means a file changed while it was read, normal in a running system.
        return match status?.code() {
            Some(0 | 1) => Ok(()),
            other => Err(io::Error::other(format!("tar stopped with {other:?}"))),
        };
    }
    Err(io::Error::other("Three wrong codes. Start again for a new one."))
}
