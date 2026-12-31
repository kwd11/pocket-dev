//! What to offer after a command fails. The failed command is never run again:
//! its error is read from the screen. Nothing here runs by itself, the user taps and presses Enter.
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub status: i32,
    pub cwd: String,
    pub command: String,
    pub output: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Put the text at the prompt.
    Type,
    /// Open an Ubuntu terminal with the text at its prompt.
    Ubuntu,
    /// Open Claude Code with the text as the question.
    Claude,
}

pub type Offer = (Kind, String);

pub struct Place<'a> {
    pub files: &'a Path,
    pub lib: &'a Path,
    pub ubuntu: bool,
}

/// Programs whose Ubuntu package has another name. Others are tried under their own name.
const PACKAGES: &[(&str, &str)] = &[
    ("pip", "python3-pip"), ("pip3", "python3-pip"), ("python", "python3"), ("node", "nodejs"), ("cargo", "cargo"),
    ("rg", "ripgrep"), ("fd", "fd-find"), ("vim", "vim"), ("gcc", "build-essential"), ("g++", "build-essential"),
    ("cc", "build-essential"), ("java", "default-jre-headless"), ("javac", "default-jdk-headless"), ("ifconfig", "net-tools"),
    ("netstat", "net-tools"), ("ping", "iputils-ping"), ("dig", "dnsutils"), ("nslookup", "dnsutils"), ("ssh", "openssh-client"),
    ("scp", "openssh-client"), ("convert", "imagemagick"), ("psql", "postgresql-client"), ("redis-cli", "redis-tools"),
    ("ps", "procps"), ("top", "procps"), ("killall", "psmisc"), ("xz", "xz-utils"), ("7z", "p7zip-full"), ("go", "golang-go"),
];

/// Reads "pd-failed|status|folder", sent by the prompt, and the lines above that prompt.
pub fn failure(title: &str, screen: &str) -> Option<Failure> {
    let mut parts = title.strip_prefix("pd-failed|")?.splitn(2, '|');
    let status = parts.next()?.parse().ok()?;
    let cwd = parts.next()?.to_string();
    let lines: Vec<&str> = screen.lines().map(str::trim_end).collect();
    let at = lines.iter().rposition(|l| l.strip_prefix("$ ").is_some_and(|c| !c.trim().is_empty()))?;
    let command = lines[at][2..].trim().to_string();
    let output = lines[at + 1..].iter().filter(|l| !l.is_empty() && !l.ends_with(&format!("exit {status}")) && **l != "$");
    let output = output.copied().collect::<Vec<_>>().join("\n");
    // `grep` and `test` fail to say "no": without a message nothing went wrong.
    (!output.is_empty()).then_some(Failure { status, cwd, command, output })
}

fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(500).collect()
}

fn corrections(f: &Failure, place: &Place) -> Vec<String> {
    let root = place.files.join("ubuntu");
    let (path, cwd) = if place.ubuntu {
        let path = ["usr/local/bin", "usr/bin", "usr/sbin"].map(|d| root.join(d).display().to_string()).join(":");
        let cwd = match f.cwd.strip_prefix("/root/projects") {
            Some(rest) => PathBuf::from(format!("/storage/emulated/0/Claude Projects{rest}")),
            None => root.join(f.cwd.trim_start_matches('/')),
        };
        (path, cwd)
    } else {
        (format!("{}:/system/bin", place.files.join("bin").display()), PathBuf::from(&f.cwd))
    };
    let out = Command::new(place.lib.join("libpay-respects.so"))
        .env_clear()
        .envs([("PATH", path.as_str()), ("_PR_NO_CONFIG", "1"), ("_PR_MODE", "echo"), ("_PR_SHELL", "/system/bin/sh"), ("_PR_SHELL_TYPE", "bash")])
        .env("HOME", place.files)
        .env("_PR_LAST_COMMAND", &f.command)
        // Always set: without it the tool runs the failed command again to see its error.
        .env("_PR_ERROR_MSG", &f.output)
        .current_dir(if cwd.is_dir() { &cwd } else { place.files })
        .stdin(std::process::Stdio::null())
        .output();
    let Ok(out) = out else { return vec![] };
    String::from_utf8_lossy(&out.stdout).split("<PR_BR>").map(clean).filter(|c| !c.is_empty() && *c != f.command).take(2).collect()
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Shows a command in a new Ubuntu terminal, ready to edit, and runs it only after Enter.
pub fn at_prompt(command: &str) -> String {
    format!(r#"read -r -e -i {} -p '$ ' c && eval "$c"; exec bash -l"#, quote(command))
}

pub fn offers(f: &Failure, place: &Place) -> Vec<Offer> {
    let mut all: Vec<Offer> = corrections(f, place).into_iter().map(|c| (Kind::Type, c)).collect();
    all.extend(others(f, place, std::fs::symlink_metadata(place.files.join("ubuntu/root/.local/bin/claude")).is_ok()));
    all
}

fn others(f: &Failure, place: &Place, claude: bool) -> Vec<Offer> {
    let mut all = Vec::new();
    let program = f.command.split_whitespace().next().unwrap_or_default();
    let plain = program.starts_with(|c: char| c.is_ascii_alphanumeric()) && program.chars().all(|c| c.is_ascii_alphanumeric() || "+-._".contains(c));
    if f.status == 127 && plain {
        if place.ubuntu {
            let package = PACKAGES.iter().find(|(p, _)| *p == program).map_or(program, |(_, package)| package);
            all.push((Kind::Type, format!("apt install -y {}", package.to_lowercase())));
        } else if crate::setup::is_ready(place.files) {
            all.push((Kind::Ubuntu, clean(&f.command)));
        }
    }
    if claude {
        let tail: String = f.output.chars().rev().take(4000).collect::<Vec<_>>().into_iter().rev().collect();
        let text = format!("This command failed in {} with exit code {}. Explain why in one or two sentences, then fix it.\n\n$ {}\n{tail}", f.cwd, f.status, f.command);
        let folder = if place.ubuntu { quote(&f.cwd) } else { "/root/projects".into() };
        all.push((Kind::Claude, format!("cd {folder}; claude {}; exec bash -l", quote(&text))));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_failed_command_and_offers_help() {
        let screen = "$ ls\na b\n\n~\n$ gti status\nbash: gti: command not found\n\n~ exit 127\n$";
        let f = failure("pd-failed|127|/root", screen).unwrap();
        assert_eq!((f.command.as_str(), f.output.as_str()), ("gti status", "bash: gti: command not found"));
        assert_eq!(failure("pd-failed|1|/root", "$ grep x y\n\n~ exit 1\n$ "), None, "a quiet failure is an answer");
        assert_eq!(failure("vim", screen), None);

        let here = Path::new("/nowhere");
        let place = Place { files: here, lib: here, ubuntu: true };
        assert_eq!(others(&Failure { command: "pip list".into(), ..f.clone() }, &place, false), [(Kind::Type, "apt install -y python3-pip".into())]);
        assert!(others(&Failure { command: "$(x) y".into(), ..f.clone() }, &place, false).is_empty());
        assert_eq!(clean("git push\r\n && ls\x07"), "git push && ls");
        let (_, ask) = others(&Failure { output: "it's $(rm x)".into(), status: 1, ..f }, &place, true).remove(0);
        assert!(ask.contains(r"it'\''s $(rm x)'; exec"), "{ask}");
    }
}
