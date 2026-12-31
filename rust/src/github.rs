//! The GitHub projects shown on the home screen, and their owners' pictures.
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use std::{fs, io};

const POPULAR: &str = "yt-dlp/yt-dlp\tDownloads video and audio
ollama/ollama\tRuns AI models on the device
neovim/neovim\tText editor for the terminal
junegunn/fzf\tFinds files and text as you type
jesseduffield/lazygit\tGit with menus instead of commands
ggml-org/llama.cpp\tFast AI models in C and C++";

static WRITING: Mutex<()> = Mutex::new(());

/// "owner/name" from a link, a clone command or the plain name. It ends up in a shell command
/// and a file path, so only GitHub's own characters pass.
fn parse(input: &str) -> Option<(String, String)> {
    let s = input.trim().trim_start_matches("git clone ").trim();
    let s = s.strip_prefix("https://").or(s.strip_prefix("http://")).unwrap_or(s);
    let s = s.strip_prefix("www.").unwrap_or(s);
    let s = s.strip_prefix("github.com/").or(s.strip_prefix("git@github.com:")).unwrap_or(s);
    let mut parts = s.split(['/', '?', '#']);
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.strip_suffix(".git").unwrap_or(name);
    let ok = |s: &str, extra: &str| !s.is_empty() && s.len() <= 100 && s.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c));
    (ok(owner, "-") && !owner.starts_with('-') && ok(name, "-_.") && name != "." && name != "..").then(|| (owner.into(), name.into()))
}

pub fn list(files: &Path) -> String {
    fs::read_to_string(files.join("github/list")).unwrap_or_else(|_| POPULAR.into())
}

fn save(files: &Path, list: &str) -> io::Result<()> {
    let dir = files.join("github");
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("list.new"), list)?;
    fs::rename(dir.join("list.new"), dir.join("list"))
}

fn without<'a>(list: &'a str, name: &'a str) -> impl Iterator<Item = &'a str> {
    list.lines().filter(move |l| !l.split('\t').next().unwrap_or_default().eq_ignore_ascii_case(name))
}

pub fn remove(files: &Path, name: &str) -> io::Result<()> {
    let _one = WRITING.lock().unwrap();
    save(files, &without(&list(files), name).collect::<Vec<_>>().join("\n"))
}

fn get(url: &str, most: u64) -> Result<Vec<u8>, ureq::Error> {
    let mut response = ureq::get(url).config().timeout_global(Some(Duration::from_secs(20))).build().call()?;
    response.body_mut().with_config().limit(most).read_to_vec()
}

/// GitHub writes emoji as :names:, which would show as words.
fn plain(text: &str) -> String {
    let word = |w: &&str| !(w.len() > 2 && w.starts_with(':') && w.ends_with(':'));
    text.split_whitespace().filter(word).collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).take(120).collect()
}

/// Looks the project up, then puts it at the top of the list.
pub fn add(files: &Path, input: &str) -> Result<(), String> {
    let (owner, name) = parse(input).ok_or("Use a GitHub link, or owner/name")?;
    let body = get(&format!("https://api.github.com/repos/{owner}/{name}"), 1 << 20).map_err(|e| match e {
        ureq::Error::StatusCode(404) => "GitHub has no public project with that name".to_string(),
        ureq::Error::StatusCode(403 | 429) => "GitHub is busy. Try again in a while".into(),
        _ => "Could not reach GitHub. Check the connection".into(),
    })?;
    let info: serde_json::Value = serde_json::from_slice(&body).map_err(|_| "GitHub sent an answer that could not be read")?;
    // A renamed project answers under its new name.
    let (owner, name) = info["full_name"].as_str().and_then(parse).unwrap_or((owner, name));
    let full = format!("{owner}/{name}");
    {
        let _one = WRITING.lock().unwrap();
        let old = list(files);
        let row = format!("{full}\t{}", plain(info["description"].as_str().unwrap_or_default()));
        let all: Vec<&str> = std::iter::once(row.as_str()).chain(without(&old, &full)).collect();
        save(files, &all.join("\n")).map_err(|e| e.to_string())?;
    }
    icons(files);
    Ok(())
}

/// Fetches the pictures that are missing. Without one the row shows GitHub's own mark.
pub fn icons(files: &Path) -> bool {
    let dir = files.join("github");
    let mut any = false;
    for line in list(files).lines() {
        let Some((owner, _)) = parse(line.split('\t').next().unwrap_or_default()) else { continue };
        let to = dir.join(format!("{owner}.png"));
        if to.exists() || fs::create_dir_all(&dir).is_err() {
            continue;
        }
        if let Ok(bytes) = get(&format!("https://github.com/{owner}.png?size=128"), 2 << 20) {
            any |= fs::write(to.with_extension("new"), bytes).and_then(|_| fs::rename(to.with_extension("new"), &to)).is_ok();
        }
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_links_and_refuses_anything_else() {
        let want = Some(("junegunn".to_string(), "fzf".to_string()));
        for s in ["junegunn/fzf", " https://github.com/junegunn/fzf.git ", "github.com/junegunn/fzf/tree/master?x=1", "git@github.com:junegunn/fzf.git", "git clone https://github.com/junegunn/fzf"] {
            assert_eq!(parse(s), want, "{s}");
        }
        for s in ["", "fzf", "a/..", "a/b;reboot", "a/$(id)", "-x/b", "../b", "https://example.com/a/b", "a/b c"] {
            assert_eq!(parse(s), None, "{s}");
        }
        assert!(POPULAR.lines().all(|l| parse(l.split('\t').next().unwrap()).is_some()));
        assert_eq!(plain(":cherry_blossom: A\tfinder\n"), "A finder");
    }

    #[test]
    fn keeps_the_list() {
        let dir = std::env::temp_dir().join(format!("ferrodeck-github-{}", std::process::id()));
        assert_eq!(list(&dir), POPULAR);
        remove(&dir, "Junegunn/FZF").unwrap();
        assert!(!list(&dir).contains("fzf") && list(&dir).lines().count() == POPULAR.lines().count() - 1);
        fs::remove_dir_all(dir).unwrap();
    }
}
