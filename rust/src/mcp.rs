//! `phone mcp`: the phone commands as tools for Claude Code, over stdin and stdout.
//! Compiled into the `phone` command, which uses no crates, so it reads and writes its own JSON.
//! Every tool goes through the app like the command does, with the same approvals.
use std::collections::BTreeMap;
use std::io::{BufRead, Write};

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    List(Vec<Json>),
    Map(BTreeMap<String, Json>),
}

impl Json {
    fn get(&self, key: &str) -> &Json {
        match self {
            Json::Map(m) => m.get(key).unwrap_or(&Json::Null),
            _ => &Json::Null,
        }
    }
    /// Text, or a whole number written as text: models send "12" and 12 alike.
    fn text(&self) -> Option<String> {
        match self {
            Json::Str(s) => Some(s.clone()),
            Json::Num(n) if n.fract() == 0.0 && *n >= 0.0 => Some(format!("{n}")),
            _ => None,
        }
    }
}

pub fn parse(s: &str) -> Option<Json> {
    let mut p = Parser { s: s.as_bytes(), at: 0 };
    let v = p.value(0)?;
    p.space();
    (p.at == p.s.len()).then_some(v)
}

struct Parser<'a> {
    s: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn space(&mut self) {
        while self.s.get(self.at).is_some_and(|c| c.is_ascii_whitespace()) {
            self.at += 1;
        }
    }
    fn eat(&mut self, c: u8) -> bool {
        self.space();
        let yes = self.s.get(self.at) == Some(&c);
        self.at += yes as usize;
        yes
    }
    fn word(&mut self, w: &str, v: Json) -> Option<Json> {
        self.s[self.at..].starts_with(w.as_bytes()).then(|| {
            self.at += w.len();
            v
        })
    }
    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > 64 {
            return None;
        }
        self.space();
        match *self.s.get(self.at)? {
            b'n' => self.word("null", Json::Null),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'"' => self.string().map(Json::Str),
            b'[' => {
                self.at += 1;
                let mut list = Vec::new();
                if self.eat(b']') {
                    return Some(Json::List(list));
                }
                loop {
                    list.push(self.value(depth + 1)?);
                    if self.eat(b']') {
                        return Some(Json::List(list));
                    }
                    self.eat(b',').then_some(())?;
                }
            }
            b'{' => {
                self.at += 1;
                let mut map = BTreeMap::new();
                if self.eat(b'}') {
                    return Some(Json::Map(map));
                }
                loop {
                    self.space();
                    let key = self.string()?;
                    self.eat(b':').then_some(())?;
                    map.insert(key, self.value(depth + 1)?);
                    if self.eat(b'}') {
                        return Some(Json::Map(map));
                    }
                    self.eat(b',').then_some(())?;
                }
            }
            _ => {
                let start = self.at;
                while self.s.get(self.at).is_some_and(|c| b"+-.eE0123456789".contains(c)) {
                    self.at += 1;
                }
                std::str::from_utf8(&self.s[start..self.at]).ok()?.parse().ok().map(Json::Num)
            }
        }
    }
    fn hex4(&mut self) -> Option<u32> {
        let h = std::str::from_utf8(self.s.get(self.at..self.at + 4)?).ok()?;
        self.at += 4;
        u32::from_str_radix(h, 16).ok()
    }
    fn string(&mut self) -> Option<String> {
        if self.s.get(self.at) != Some(&b'"') {
            return None;
        }
        self.at += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.s.get(self.at)?;
            self.at += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.s.get(self.at)?;
                    self.at += 1;
                    let ch = match e {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => {
                            let mut n = self.hex4()?;
                            if (0xd800..0xdc00).contains(&n) && self.s[self.at..].starts_with(b"\\u") {
                                self.at += 2;
                                n = 0x10000 + ((n - 0xd800) << 10) + (self.hex4()?.checked_sub(0xdc00)?);
                            }
                            char::from_u32(n).unwrap_or('\u{fffd}')
                        }
                        other => other as char,
                    };
                    out.extend(ch.encode_utf8(&mut [0; 4]).as_bytes());
                }
                c => out.push(c),
            }
        }
    }
}

pub fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out + "\""
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Name, what it does, and its arguments: (name, type, description, required).
type Tool = (&'static str, &'static str, &'static [(&'static str, &'static str, &'static str, bool)]);
const PACKAGE: (&str, &str, &str, bool) = ("package", "string", "Package name of an app installed with install or debug, e.g. com.my.app", true);

const TOOLS: &[Tool] = &[
    ("debug", "Build-test loop in one call: installs the APK if given, opens the app, then returns any crash on start, its latest log lines and a screenshot. The user approves installs on the phone.",
        &[PACKAGE, ("apk", "string", "Absolute path of an APK to install first, e.g. /root/projects/my-app/app/build/outputs/apk/debug/app-debug.apk", false), ("lines", "integer", "Log lines to return, default 80", false)]),
    ("install", "Install or update an APK you built. The user approves it on the phone. Returns the package name.", &[("apk", "string", "Absolute path of the APK", true)]),
    ("launch", "Force-stop and open an app, then report a crash on start if there was one.", &[PACKAGE]),
    ("crash", "The app's last crash.", &[PACKAGE]),
    ("log", "The app's latest log lines.", &[PACKAGE, ("lines", "integer", "How many, default 200", false)]),
    ("stop", "Close the app.", &[PACKAGE]),
    ("screenshot", "The screen as a picture. Only while one of your apps is on screen.", &[]),
    ("ui", "What is on screen, as XML with each element's bounds. Only while one of your apps is on screen.", &[]),
    ("tap", "Tap at screen pixels.", &[("x", "integer", "", true), ("y", "integer", "", true)]),
    ("swipe", "Swipe between two points in screen pixels.", &[("x1", "integer", "", true), ("y1", "integer", "", true), ("x2", "integer", "", true), ("y2", "integer", "", true)]),
    ("type_text", "Type text into the focused field.", &[("text", "string", "", true)]),
    ("back", "Press the back button.", &[]),
    ("info", "Phone model, Android version and cores.", &[]),
    ("open_link", "Open an http or https link on the phone.", &[("url", "string", "", true)]),
];

fn tool_list() -> String {
    let tools: Vec<String> = TOOLS.iter().map(|(name, about, args)| {
        let props: Vec<String> = args.iter().map(|(n, t, d, _)| format!("{}:{{\"type\":{},\"description\":{}}}", quote(n), quote(t), quote(d))).collect();
        let required: Vec<String> = args.iter().filter(|a| a.3).map(|a| quote(a.0)).collect();
        format!("{{\"name\":{},\"description\":{},\"inputSchema\":{{\"type\":\"object\",\"properties\":{{{}}},\"required\":[{}]}}}}",
            quote(name), quote(about), props.join(","), required.join(","))
    }).collect();
    format!("{{\"tools\":[{}]}}", tools.join(","))
}

/// One piece of a tool's answer.
enum Part {
    Text(String),
    Png(Vec<u8>),
}

fn content(parts: &[Part], error: bool) -> String {
    let parts: Vec<String> = parts.iter().map(|p| match p {
        Part::Text(t) => format!("{{\"type\":\"text\",\"text\":{}}}", quote(t)),
        Part::Png(b) => format!("{{\"type\":\"image\",\"mimeType\":\"image/png\",\"data\":\"{}\"}}", base64(b)),
    }).collect();
    format!("{{\"content\":[{}],\"isError\":{error}}}", parts.join(","))
}

fn words(output: &[u8]) -> String {
    let t = String::from_utf8_lossy(output).trim().to_string();
    if t.is_empty() { "(nothing)".into() } else { t }
}

/// Runs a tool; `phone` sends one command to the app and returns its exit code and output.
fn call_tool(name: &str, args: &Json, phone: &mut dyn FnMut(&[String]) -> (u8, Vec<u8>)) -> String {
    let arg = |k: &str| args.get(k).text();
    let need = |k: &str| arg(k).ok_or(format!("missing argument: {k}"));
    let line = |parts: &[&str]| parts.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let simple = |cmd: Result<Vec<String>, String>, phone: &mut dyn FnMut(&[String]) -> (u8, Vec<u8>)| match cmd {
        Ok(cmd) => {
            let (code, out) = phone(&cmd);
            content(&[Part::Text(words(&out))], code != 0)
        }
        Err(e) => content(&[Part::Text(e)], true),
    };
    match name {
        "info" => simple(Ok(line(&["info"])), phone),
        "open_link" => simple(need("url").map(|u| line(&["open", &u])), phone),
        "install" => simple(need("apk").map(|a| line(&["install", &a])), phone),
        "launch" | "crash" | "stop" => simple(need("package").map(|p| line(&[name, &p])), phone),
        "log" => simple(need("package").map(|p| line(&["log", &p, &arg("lines").unwrap_or("200".into())])), phone),
        "ui" => simple(Ok(line(&["ui"])), phone),
        "back" => simple(Ok(line(&["back"])), phone),
        "type_text" => simple(need("text").map(|t| line(&["text", &t])), phone),
        "tap" => simple(need("x").and_then(|x| Ok(line(&["tap", &x, &need("y")?]))), phone),
        "swipe" => simple((|| Ok(line(&["swipe", &need("x1")?, &need("y1")?, &need("x2")?, &need("y2")?])))(), phone),
        "screenshot" => match phone(&line(&["shot"])) {
            (0, png) => content(&[Part::Png(png)], false),
            (_, out) => content(&[Part::Text(words(&out))], true),
        },
        "debug" => {
            let package = match need("package") {
                Ok(p) => p,
                Err(e) => return content(&[Part::Text(e)], true),
            };
            let mut parts = Vec::new();
            if let Some(apk) = arg("apk") {
                let (code, out) = phone(&line(&["install", &apk]));
                parts.push(Part::Text(format!("Install:\n{}", words(&out))));
                if code != 0 {
                    return content(&parts, true);
                }
            }
            let (code, out) = phone(&line(&["launch", &package]));
            let started = words(&out);
            let crashed = ["FATAL EXCEPTION", "Fatal signal"].iter().any(|s| started.contains(s));
            parts.push(Part::Text(format!("Launch{}:\n{started}", if crashed { " (it crashed)" } else { "" })));
            if code != 0 && !crashed {
                return content(&parts, true);
            }
            let (_, log) = phone(&line(&["log", &package, &arg("lines").unwrap_or("80".into())]));
            parts.push(Part::Text(format!("Latest log:\n{}", words(&log))));
            match phone(&line(&["shot"])) {
                (0, png) => parts.push(Part::Png(png)),
                (_, out) => parts.push(Part::Text(format!("No screenshot: {}", words(&out)))),
            }
            content(&parts, crashed)
        }
        _ => content(&[Part::Text(format!("no tool called {name}"))], true),
    }
}

/// The answer to one message, or nothing for a notification.
pub fn answer(message: &str, phone: &mut dyn FnMut(&[String]) -> (u8, Vec<u8>)) -> Option<String> {
    let Some(m) = parse(message) else {
        return Some("{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32700,\"message\":\"not JSON\"}}".into());
    };
    let id = match m.get("id") {
        Json::Null => return None,
        Json::Num(n) => format!("{n}"),
        Json::Str(s) => quote(s),
        _ => return None,
    };
    let params = m.get("params");
    let result = match m.get("method") {
        Json::Str(s) if s == "initialize" => {
            let version = params.get("protocolVersion").text().unwrap_or("2025-06-18".into());
            format!("{{\"protocolVersion\":{},\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"phone\",\"version\":\"{}\"}}}}",
                quote(&version), option_env!("CARGO_PKG_VERSION").unwrap_or("0"))
        }
        Json::Str(s) if s == "ping" => "{}".into(),
        Json::Str(s) if s == "tools/list" => tool_list(),
        Json::Str(s) if s == "tools/call" => {
            let name = params.get("name").text().unwrap_or_default();
            call_tool(&name, params.get("arguments"), phone)
        }
        _ => return Some(format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"error\":{{\"code\":-32601,\"message\":\"unknown method\"}}}}")),
    };
    Some(format!("{{\"jsonrpc\":\"2.0\",\"id\":{id},\"result\":{result}}}"))
}

/// One JSON message per line, until stdin closes.
pub fn serve(phone: &mut dyn FnMut(&[String]) -> (u8, Vec<u8>)) {
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = answer(&line, phone) {
            if writeln!(out, "{reply}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_json() {
        let v = parse(r#" {"a": [1, -2.5e1, true, null], "b": "x\"\u00e9\ud83d\ude00\n"} "#).unwrap();
        assert_eq!(v.get("a"), &Json::List(vec![Json::Num(1.0), Json::Num(-25.0), Json::Bool(true), Json::Null]));
        assert_eq!(v.get("b"), &Json::Str("x\"é😀\n".into()));
        assert_eq!(parse("{\"a\":1} x"), None);
        assert_eq!(parse(&"[".repeat(100)), None, "deep nesting is refused, not a stack overflow");
        assert_eq!(quote("a\"b\\\n\u{1}"), r#""a\"b\\\n\u0001""#);
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert!(parse(&tool_list()).is_some(), "the tool list is valid JSON");
    }

    #[test]
    fn answers_like_an_mcp_server() {
        let mut sent: Vec<Vec<String>> = Vec::new();
        let mut phone = |a: &[String]| {
            sent.push(a.to_vec());
            match a[0].as_str() {
                "launch" => (0, b"FATAL EXCEPTION: main\njava.lang.NullPointerException".to_vec()),
                "shot" => (1, b"phone: none of your apps is on screen".to_vec()),
                _ => (0, b"ok".to_vec()),
            }
        };
        let init = answer(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#, &mut phone).unwrap();
        assert!(init.contains("\"protocolVersion\":\"2025-03-26\"") && parse(&init).is_some());
        assert_eq!(answer(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, &mut phone), None);
        let list = parse(&answer(r#"{"jsonrpc":"2.0","id":"a","method":"tools/list"}"#, &mut phone).unwrap()).unwrap();
        let Json::List(tools) = list.get("result").get("tools") else { panic!() };
        assert_eq!(tools.len(), TOOLS.len());

        let tap = answer(r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"tap","arguments":{"x":10,"y":"20"}}}"#, &mut phone).unwrap();
        assert!(tap.contains("\"isError\":false"));
        let debug = answer(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"debug","arguments":{"package":"com.my.app","apk":"a.apk"}}}"#, &mut phone).unwrap();
        assert!(debug.contains("(it crashed)") && debug.contains("No screenshot") && debug.contains("\"isError\":true"));
        let missing = answer(r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"log","arguments":{}}}"#, &mut phone).unwrap();
        assert!(missing.contains("missing argument: package"));
        assert!(answer(r#"{"jsonrpc":"2.0","id":5,"method":"nope"}"#, &mut phone).unwrap().contains("-32601"));
        assert_eq!(sent, [
            vec!["tap", "10", "20"],
            vec!["install", "a.apk"],
            vec!["launch", "com.my.app"],
            vec!["log", "com.my.app", "80"],
            vec!["shot"],
        ].map(|v| v.iter().map(|s| s.to_string()).collect::<Vec<_>>()));
    }
}
