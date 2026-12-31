# Pocket Dev

Use an Android phone as the computer: a fast terminal with Ubuntu 24.04 and native Rust tools. No root and no PC needed.

Made for people who do not have a PC or server running 24/7: the phone in your pocket does the work.

> **Status: early.** Tested on one phone (Infinix X6855, Android 16).

## What it does

- **Ubuntu terminal.** Installs Ubuntu 24.04 on first start. `apt` packages run through [proot](https://github.com/termux/proot), so the phone does not need root.
- **Android terminal.** A Rust shell ([brush](https://github.com/reubeno/brush)), [coreutils](https://github.com/uutils/coreutils), `rg` and `fd`, compiled for Android and run without any Linux layer in between.
- **GPU drawing.** The screen is drawn with OpenGL ES 3, and only when something changes.
- **Any keyboard.** Uses a normal text field, so keyboards can offer voice typing.
- **GitHub projects.** A list on the home screen. Paste a link to add any public project, press Add to download its code into Ubuntu, hold a row to take it off.
- **Asks before root.** `phone root "command"` shows the full command and runs it only if you approve. It works only on a phone that is already rooted.

## Requirements

Android 11 or later, a 64-bit ARM processor and OpenGL ES 3.

## Install

Download `pocket-dev-0.1.0.apk` from [Releases](https://github.com/kwd11/pocket-dev/releases), open it on the phone and allow installs from your browser or file manager when Android asks. The first start downloads Ubuntu.

## Commands

| Command | What it does |
| --- | --- |
| `phone info` | Model, Android version and cores |
| `phone open https://...` | Opens a link in the phone's browser |
| `phone root "command"` | Runs one command as root, after you approve it |
| `phone install app.apk` | Installs an app you built, after you approve it |
| `phone launch`, `log`, `crash`, `stop` | Test the apps you installed this way |
| `phone shot`, `ui`, `tap`, `swipe`, `text`, `back` | See and use your app while it is on screen |

Everything except `info` and `open` needs a rooted phone.

Hold text to select and copy it. Pinch to change the text size. Hold a tab to close it.

## Build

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
- Some phones freeze apps in the background, even with terminals running. On the Infinix X6855 this happens about 5 seconds after you leave the app: programs pause until you come back. The app cannot turn this off itself.

## Licence

Pocket Dev's own code is under the [MIT licence](LICENSE). The APK also contains programs under their own licences, including GPL and AGPL. Each release has their source attached. See [THIRD_PARTY.md](THIRD_PARTY.md).
