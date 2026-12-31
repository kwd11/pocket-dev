//! `phone install`, `launch`, `log`, `shot` and the rest: building and testing apps on this phone.
//! They need root, act only on apps installed through here, and screen commands need one on screen.
use crate::bridge::{approved, Phone};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::{fs, process::Command};

pub type Reply = (u8, Vec<u8>);

static ALLOWED: AtomicBool = AtomicBool::new(false);

fn fail(text: &str) -> Reply {
    (1, format!("phone: {text}\n").into_bytes())
}

fn su(command: &str) -> Reply {
    match Command::new("su").args(["-c", command]).output() {
        Ok(o) => (o.status.code().unwrap_or(1) as u8, [o.stdout, o.stderr].concat()),
        Err(_) => fail("this phone is not rooted"),
    }
}

pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

fn is_package(s: &str) -> bool {
    s.contains('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_')
}

/// Never controllable, even after updating itself: a terminal could tap its own approval buttons.
const SELF: &str = "dz.kwadro.ferrodeck";

fn installed_here(list: &str) -> Vec<String> {
    list.lines().filter(|p| *p != SELF).map(String::from).collect()
}

/// The shell command for a request, or why it is refused. `mine` lists the apps installed here.
fn command(args: &[&str], mine: &[String]) -> Result<(String, bool), String> {
    let number = |s: &&str| s.parse::<u32>().ok().filter(|n| *n <= 100_000).ok_or(format!("not a number: {s}"));
    let package = |p: &str| match is_package(p) && mine.iter().any(|m| m == p) {
        true => Ok(p.to_string()),
        false => Err(format!("{p} was not installed with 'phone install'")),
    };
    let uid = "$(stat -c %u /data/data/";
    Ok(match args {
        ["launch", p] => {
            let p = package(p)?;
            (format!("T=$(date '+%m-%d %H:%M:%S.000'); am force-stop {p}; am start -W -n $(cmd package resolve-activity --brief {p} | tail -n 1); sleep 2; logcat -b crash -d -T \"$T\" --uid={uid}{p})"), false)
        }
        ["crash", p] => (format!("logcat -b crash -d -t 200 --uid={uid}{})", package(p)?), false),
        ["log", p] => (format!("logcat -d -t 200 --uid={uid}{})", package(p)?), false),
        ["log", p, n] => (format!("logcat -d -t {} --uid={uid}{})", number(n)?, package(p)?), false),
        ["stop", p] => (format!("am force-stop {}", package(p)?), false),
        ["shot"] => ("screencap -p".into(), true),
        ["ui"] => ("F=/data/local/tmp/pocketdev-ui.xml; uiautomator dump $F >/dev/null && cat $F; rm -f $F".into(), true),
        ["tap", x, y] => (format!("input tap {} {}", number(x)?, number(y)?), true),
        ["swipe", a, b, c, d] => (format!("input swipe {} {} {} {}", number(a)?, number(b)?, number(c)?, number(d)?), true),
        ["text", t] => (format!("input text {}", quote(&t.replace(' ', "%s"))), true),
        ["back"] => ("input keyevent 4".into(), true),
        _ => return Err("run 'phone' to see the commands".into()),
    })
}

pub fn handle(phone: &impl Phone, run: &Path, args: &[&str]) -> Reply {
    let list = run.join("../builds");
    let mine = installed_here(&fs::read_to_string(&list).unwrap_or_default());
    if let ["install", name] = args {
        // The `phone` command puts the file in the run folder and sends only its name.
        if name.contains('/') || !name.ends_with(".apk") {
            return fail("not an APK");
        }
        // Moved out of the folder Ubuntu can write to: what gets installed is what was approved.
        let apk = run.join("..").join(format!("install-{name}"));
        if fs::rename(run.join(name), &apk).is_err() {
            return fail("the APK did not arrive");
        }
        let reply = install(phone, &apk, &list, &mine);
        let _ = fs::remove_file(apk);
        return reply;
    }
    let (command, on_screen) = match command(args, &mine) {
        Ok(c) => c,
        Err(e) => return fail(&e),
    };
    if !ALLOWED.load(Acquire) {
        let what = "Open, stop, read logs, tap and take screenshots, only for apps you installed from Pocket Dev. Lasts until Pocket Dev closes.";
        if !approved(phone, "Let terminals test your apps?", what) {
            return fail("the user said no");
        }
        ALLOWED.store(true, Release);
    }
    if on_screen {
        let (_, focus) = su("dumpsys window | grep mCurrentFocus");
        let focus = String::from_utf8_lossy(&focus).into_owned();
        if !mine.iter().any(|m| focus.contains(&format!(" {m}/"))) {
            return fail("none of your apps is on screen, run 'phone launch <package>' first");
        }
    }
    su(&command)
}

fn install(phone: &impl Phone, apk: &Path, list: &Path, mine: &[String]) -> Reply {
    let package = phone.package_of(apk);
    if !is_package(&package) {
        return fail("this file is not a valid APK");
    }
    if !approved(phone, "Install this app?", &package) {
        return fail("the user said no");
    }
    let size = apk.metadata().map_or(0, |m| m.len());
    let (code, output) = su(&format!("cat {} | pm install -r -t -S {size}", quote(&apk.display().to_string())));
    if code == 0 && !mine.contains(&package) {
        let _ = fs::write(list, [mine, &[package.clone()]].concat().join("\n"));
    }
    (code, [package.into_bytes(), b"\n".to_vec(), output].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_other_apps_and_shell_tricks() {
        let mine = ["com.my.app".to_string()];
        assert!(command(&["stop", "com.my.app"], &mine).is_ok());
        assert!(command(&["stop", "com.whatsapp"], &mine).is_err());
        assert!(command(&["stop", "com.my.app;reboot"], &["com.my.app;reboot".into()]).is_err());
        assert_eq!(installed_here("com.my.app\ndz.kwadro.ferrodeck"), mine);
        assert!(command(&["tap", "1", "$(reboot)"], &mine).is_err());
        assert_eq!(command(&["text", "it's; reboot"], &mine).unwrap().0, r"input text 'it'\''s;%sreboot'");
    }
}
