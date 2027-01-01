# Pocket Dev: run Ubuntu Linux and Claude Code on Android, no root

[![Download APK](https://img.shields.io/github/v/release/kwd11/pocket-dev?label=Download%20APK)](https://github.com/kwd11/pocket-dev/releases/latest) [![MIT licence](https://img.shields.io/github/license/kwd11/pocket-dev)](LICENSE)

Pocket Dev turns an Android phone into a Linux computer for coding. It is a free, open-source terminal app with Ubuntu 24.04, Claude Code and fast tools written in Rust. It needs no root and no PC.

Made for people who do not have a PC or server running 24/7: the phone in your pocket does the work.

**[Download the APK](https://github.com/kwd11/pocket-dev/releases/latest)** for Android 11 or later.

> **Status: early.** Tested on one phone (Infinix X6855, Android 16).

## What it does

- **Ubuntu terminal.** Installs Ubuntu 24.04 on first start. `apt` packages run through [proot](https://github.com/termux/proot), so the phone does not need root.
- **Claude Code on your phone.** Opens Claude Code in Ubuntu from the home screen. You need your own Claude account.
- **Developer tools in one tap.** Python, Node.js, Rust, C and C++, or the Android SDK to build APKs on the phone itself.
- **Android terminal.** A Rust shell ([brush](https://github.com/reubeno/brush)), [coreutils](https://github.com/uutils/coreutils), `rg` and `fd`, compiled for Android and run without any Linux layer in between.
- **GPU drawing.** The screen is drawn with OpenGL ES 3, and only when something changes.
- **Any keyboard.** Uses a normal text field, so keyboards can offer voice typing.
- **GitHub projects.** A list on the home screen. Paste a link to add any public project, press Add to download its code into Ubuntu, hold a row to take it off.
- **Keeps running.** "Keep running" on the home screen asks Android not to pause terminals while you use other apps. On rooted Infinix, Tecno and itel phones, its root option also puts Pocket Dev on the list of apps the phone never freezes. It also turns off Android's limit on background child processes, for the whole phone.
- **Answer over other apps.** Requests for root and installs can appear on top of the app you are using, with the full command. Off until you allow it.
- **Asks before root.** `phone root "command"` shows the full command and runs it only if you approve. It works only on a phone that is already rooted.

## Requirements

Android 11 or later, a 64-bit ARM processor and OpenGL ES 3.

## Install Ubuntu on Android with Pocket Dev

1. Download the APK from [Releases](https://github.com/kwd11/pocket-dev/releases/latest) on your phone.
2. Open it, and allow installs from your browser or file manager when Android asks.
3. Open Pocket Dev and tap **Install Ubuntu**. The download is about 30 MB.

## Commands

| Command | What it does |
| --- | --- |
| `phone info` | Model, Android version and cores |
| `phone open https://...` | Opens a link in the phone's browser |
| `phone root "command"` | Runs one command as root, after you approve it |
| `phone install app.apk` | Installs an app you built, after you approve it |
| `phone launch`, `log`, `crash`, `stop` | Test the apps you installed this way |
| `phone shot`, `ui`, `tap`, `swipe`, `text`, `back` | See and use your app while it is on screen |
| `phone mcp` | The same commands (except `root`) as tools for Claude Code, plus `debug`: install, open, then crash, log and screenshot in one go. Added to Claude Code for you |

Everything except `info` and `open` needs a rooted phone.

Hold text to select and copy it. Pinch to change the text size. Hold a tab to close it.

## Build from source

You need Android SDK 35, the NDK, JDK 17, Gradle 8.10, `gawk`, `make` and Rust:

```bash
rustup target add aarch64-linux-android aarch64-unknown-linux-musl
bash build.sh
```

The first build also compiles proot and the native tools, which takes a while. Run the tests with `cd rust && cargo test`.

## How it fits together

| Part | Where |
| --- | --- |
| Terminal and child processes | `rust/src/session.rs` |
| GPU renderer | `rust/src/render.rs` |
| Ubuntu download, check and start | `rust/src/setup.rs` |
| GitHub list | `rust/src/github.rs` |
| Phone commands and approval | `rust/src/bridge.rs`, `rust/src/control.rs` |
| Screens, keyboard and touch | `app/src/main/kotlin` |

Android requires the screens and the keyboard connection to be Kotlin or Java. Everything behind them is Rust, apart from proot, which is C.

## Known limits

- No systemd or Docker: both need kernel features Android does not give apps.
- Programs inside Ubuntu cannot use the GPU yet.
- Colour emoji are not drawn, and Arabic letters are not joined.
- Android 12 and later may stop programs when an app runs many at once.
- Some phones freeze apps in the background, even with terminals running. On the Infinix X6855 this happens about 10 seconds after you leave the app: programs pause until you come back. Tap "Keep running" on the home screen. Without root this may not be enough on these phones; the root option adds a small module and needs a restart.

## Questions

**Can I run Linux on Android without root?** Yes. Pocket Dev runs Ubuntu 24.04 through proot, which needs no root. Only commands such as `phone root` and `phone install` need a rooted phone.

**Can I run Claude Code on an Android phone?** Yes, inside the app's Ubuntu. It needs an internet connection and your own Claude account. Pocket Dev is an independent project and is not made or endorsed by Anthropic.

**Can I build Android apps on the phone?** Yes. Add "Android apps" on the home screen, then build with Gradle.

**Is it Termux?** No, it is a separate app. It uses Termux's version of proot to run Ubuntu.

**Can it work as a server running 24/7?** Only if your phone lets apps run in the background. Some phones freeze them: see [Known limits](#known-limits).

## Licence

Pocket Dev's own code is under the [MIT licence](LICENSE). The APK also contains programs under their own licences, including GPL and AGPL. Each release has their source attached. See [THIRD_PARTY.md](THIRD_PARTY.md).
