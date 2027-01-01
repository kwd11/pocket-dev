// Compiled on its own (see build.sh): static, so one file runs both on Android and inside Ubuntu.
#[allow(dead_code)]
#[path = "../bridge.rs"]
mod bridge;
#[path = "../mcp.rs"]
mod mcp;

use std::{fs, io::Write, path::Path, process::exit};

const HELP: &str = "\
phone info                    model, Android version and cores
phone open https://...        open a link
phone root \"command\"          run as Android root (asks every time)
phone install app.apk         install or update an app you built (asks every time)
phone launch com.my.app       open it, and report a crash on start
phone crash com.my.app        last crash
phone log com.my.app [200]    its log lines
phone stop com.my.app         close it
phone shot screen.png         screenshot, only while your app is on screen
phone ui                      what is on screen, as XML
phone tap X Y | swipe X Y X2 Y2 | text \"hi\" | back
phone mcp                     all of these as tools for Claude Code, plus debug
";

fn die(text: String) -> ! {
    eprintln!("phone: {text}");
    exit(1)
}

/// One command to the app. An APK goes into the app's folder first, and only its name is sent.
fn send(socket: &str, mut args: Vec<String>) -> Result<(u8, Vec<u8>), String> {
    let mut copied = None;
    if args[0] == "install" && args.len() == 2 {
        let name = format!("{}.apk", std::process::id());
        let to = Path::new(socket).with_file_name(&name);
        fs::copy(&args[1], &to).map_err(|e| format!("{}: {e}", args[1]))?;
        args[1] = name;
        copied = Some(to);
    }
    let reply = bridge::call(socket, &args).map_err(|_| "Pocket Dev did not answer. Is the app open?".to_string());
    // The app moves the file away when it gets it; left behind only if it never answered.
    if let (Err(_), Some(to)) = (&reply, copied) {
        let _ = fs::remove_file(to);
    }
    reply
}

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "help" {
        print!("{HELP}");
        return;
    }
    let socket = std::env::var("FERRODECK_SOCK").unwrap_or("/run/ferrodeck.sock".into());
    if args[0] == "mcp" {
        mcp::serve(&mut |a: &[String]| send(&socket, a.to_vec()).unwrap_or_else(|e| (1, format!("phone: {e}\n").into_bytes())));
        return;
    }
    let mut save = None;
    if args[0] == "shot" {
        save = Some(args.drain(1..).next().unwrap_or("screenshot.png".into()));
    }
    let (code, output) = send(&socket, args).unwrap_or_else(|e| die(e));
    match save.filter(|_| code == 0) {
        Some(file) => match fs::write(&file, output) {
            Ok(()) => println!("Saved {file}"),
            Err(e) => die(format!("{file}: {e}")),
        },
        None => drop(std::io::stdout().write_all(&output)),
    }
    exit(code.into());
}
