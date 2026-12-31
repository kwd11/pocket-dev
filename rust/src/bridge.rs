//! Lets programs in a terminal ask the phone for things. Root always needs the user's approval.
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use std::{fs, process::Command, thread};

static WAITING: Mutex<Option<HashMap<i32, Sender<bool>>>> = Mutex::new(None);

pub trait Phone: Send + Sync + 'static {
    fn info(&self) -> String;
    fn open(&self, url: &str) -> bool;
    /// Shows the approval sheet; the answer comes back through `answer`.
    fn ask(&self, id: i32, title: &str, detail: &str);
    /// The package name inside an APK, or nothing if it is not one.
    fn package_of(&self, apk: &Path) -> String;
    /// The request is over: hide its sheet if it is still up.
    fn dismiss(&self, id: i32);
}

pub fn answer(id: i32, allowed: bool) {
    if let Some(reply) = WAITING.lock().unwrap().get_or_insert_default().remove(&id) {
        let _ = reply.send(allowed);
    }
}

thread_local! {
    /// The connection this thread answers.
    static CLIENT: std::cell::Cell<i32> = const { std::cell::Cell::new(-1) };
}

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}
extern "C" {
    // Declared here because this file is also compiled alone, without any crate.
    fn poll(fds: *mut PollFd, count: std::ffi::c_ulong, ms: i32) -> i32;
}

/// Whether the asking program was stopped: what it asked for must not run any more.
fn gone() -> bool {
    const HANG_UP: i16 = 0x10;
    let mut client = PollFd { fd: CLIENT.get(), events: 0, revents: 0 };
    unsafe { poll(&mut client, 1, 0) == 1 && client.revents & HANG_UP != 0 }
}

pub fn approved(phone: &impl Phone, title: &str, detail: &str) -> bool {
    static NEXT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(1);
    let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (reply, wait) = channel();
    WAITING.lock().unwrap().get_or_insert_default().insert(id, reply);
    phone.ask(id, title, detail);
    let ends = Instant::now() + Duration::from_secs(300);
    let allowed = loop {
        match wait.recv_timeout(Duration::from_millis(300)) {
            Ok(yes) => break yes && !gone(),
            Err(RecvTimeoutError::Timeout) if Instant::now() < ends && !gone() => {}
            Err(_) => break false,
        }
    };
    WAITING.lock().unwrap().get_or_insert_default().remove(&id);
    phone.dismiss(id);
    allowed
}

fn handle(phone: &impl Phone, run: &Path, args: &[&str]) -> (u8, Vec<u8>) {
    match args {
        ["info"] => (0, phone.info().into_bytes()),
        ["open", url] if url.starts_with("https://") || url.starts_with("http://") => {
            if phone.open(url) { (0, vec![]) } else { (1, b"No app can open this link.\n".to_vec()) }
        }
        ["root", command] => {
            if !approved(phone, "Run this as root?", command) {
                return (1, b"Not approved.\n".to_vec());
            }
            match Command::new("su").args(["-c", command]).output() {
                Ok(o) => (o.status.code().unwrap_or(1) as u8, [o.stdout, o.stderr].concat()),
                Err(_) => (1, b"This phone is not rooted.\n".to_vec()),
            }
        }
        #[cfg(not(phone_command))]
        _ => crate::control::handle(phone, run, args),
        #[cfg(phone_command)]
        _ => (2, run.display().to_string().into_bytes()),
    }
}

fn serve_one(phone: &impl Phone, run: &Path, mut stream: UnixStream) -> io::Result<()> {
    let mut request = String::new();
    (&stream).take(1 << 20).read_to_string(&mut request)?;
    CLIENT.set(stream.as_raw_fd());
    let (code, output) = handle(phone, run, &request.split('\0').collect::<Vec<_>>());
    stream.write_all(&[code])?;
    stream.write_all(&output)
}

/// The socket is inside the app's private folder, so no other app can reach it.
pub fn serve(socket: &Path, phone: impl Phone) -> io::Result<()> {
    fs::create_dir_all(socket.parent().unwrap())?;
    let _ = fs::remove_file(socket);
    let listener = UnixListener::bind(socket)?;
    let phone = std::sync::Arc::new((phone, socket.parent().unwrap().to_path_buf()));
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let phone = phone.clone();
            thread::spawn(move || serve_one(&phone.0, &phone.1, stream));
        }
    });
    Ok(())
}

/// The other end, used by the `phone` command.
pub fn call(socket: &str, args: &[String]) -> io::Result<(u8, Vec<u8>)> {
    let mut stream = UnixStream::connect(socket)?;
    stream.write_all(args.join("\0").as_bytes())?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut reply = Vec::new();
    stream.read_to_end(&mut reply)?;
    if reply.is_empty() {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok((reply.remove(0), reply))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    static DISMISSED: AtomicU32 = AtomicU32::new(0);
    struct Fake;
    impl Phone for Fake {
        fn info(&self) -> String {
            "test phone\n".into()
        }
        fn open(&self, _: &str) -> bool {
            true
        }
        fn package_of(&self, _: &Path) -> String {
            String::new()
        }
        fn ask(&self, id: i32, _: &str, command: &str) {
            if command == "late" {
                return;
            }
            assert_eq!(command, "id -u");
            thread::spawn(move || answer(id, false));
        }
        fn dismiss(&self, _: i32) {
            DISMISSED.fetch_add(1, SeqCst);
        }
    }

    #[test]
    fn root_needs_a_yes() {
        let socket = std::env::temp_dir().join(format!("fd-{}.sock", std::process::id()));
        serve(&socket, Fake).unwrap();
        let ask = |a: &[&str]| call(socket.to_str().unwrap(), &a.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
        assert_eq!(ask(&["info"]), (0, b"test phone\n".to_vec()));
        assert_eq!(ask(&["root", "id -u"]), (1, b"Not approved.\n".to_vec()));
        assert_eq!(ask(&["open", "file:///etc/passwd"]).0, 1);
        // Stopped before the answer: a late yes must not run it.
        let mut stream = UnixStream::connect(&socket).unwrap();
        stream.write_all(b"root\0late").unwrap();
        stream.shutdown(std::net::Shutdown::Write).unwrap();
        while DISMISSED.load(SeqCst) < 1 { thread::sleep(Duration::from_millis(5)); }
        drop(stream);
        let start = Instant::now();
        while DISMISSED.load(SeqCst) < 2 {
            assert!(start.elapsed() < Duration::from_secs(5), "the request outlived its program");
            thread::sleep(Duration::from_millis(5));
        }
        fs::remove_file(socket).unwrap();
    }
}
