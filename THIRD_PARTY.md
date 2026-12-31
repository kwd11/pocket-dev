# Third-party software

| Project | Used as | Licence |
| --- | --- | --- |
| [proot (Termux)](https://github.com/termux/proot), commit 38186ea | Separate program in the APK | GPL-2.0-or-later |
| [talloc](https://talloc.samba.org) 2.4.4 | Linked into proot | LGPL-3.0-or-later |
| [brush](https://github.com/reubeno/brush) | Separate program in the APK | MIT |
| [uutils coreutils](https://github.com/uutils/coreutils) | Separate program in the APK | MIT |
| [ripgrep](https://github.com/BurntSushi/ripgrep) | Separate program in the APK | MIT or Unlicense |
| [fd](https://github.com/sharkdp/fd) | Separate program in the APK | MIT or Apache-2.0 |
| [pay-respects](https://github.com/iffse/pay-respects) 0.9.0 | Separate program in the APK, suggests fixes for failed commands | AGPL-3.0-or-later |
| [sd](https://github.com/chmln/sd), [zoxide](https://github.com/ajeetdsouza/zoxide), [jaq](https://github.com/01mf02/jaq), [xh](https://github.com/ducaale/xh), [bottom](https://github.com/ClementTsang/bottom) | Separate programs in the APK | MIT |
| [eza](https://github.com/eza-community/eza) | Separate program in the APK | EUPL-1.2 |
| [dust](https://github.com/bootandy/dust) | Separate program in the APK | Apache-2.0 |
| [bat](https://github.com/sharkdp/bat) | Separate program in the APK | MIT or Apache-2.0 |
| [alacritty_terminal](https://github.com/alacritty/alacritty) | Rust library | Apache-2.0 |
| [Lucide](https://lucide.dev) 0.460.0 | Line icons | ISC |
| [Simple Icons](https://simpleicons.org) 13.21.0 | Logos of Claude, Ubuntu, Android, Python, Node.js, Rust, C++ and GitHub. Each remains its owner's trademark | CC0-1.0 |
| [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) | Font | OFL-1.1, text in `app/src/main/assets/OFL.txt` |

The other Rust libraries are listed in `rust/Cargo.lock`. Ubuntu is downloaded by the user from Canonical and is not part of the APK.

proot is unmodified. `build.sh` fetches its exact source and builds it, and `native/talloc-shim` holds the only file added for talloc. Anyone who publishes an APK must also offer that source, and pay-respects' source too.

The 0.1.0 APK does not contain xh or bottom.
