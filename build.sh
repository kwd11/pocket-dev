#!/bin/bash
# Builds proot, the Rust library and the native tools, then the APK. Run: bash build.sh [--tools]
# Needs: Android SDK 35, NDK, JDK 17, Gradle 8.10, Rust with the aarch64-linux-android and aarch64-unknown-linux-musl targets, gawk, make.
set -euo pipefail
cd "$(dirname "$0")"; HERE=$PWD
OUT=${FERRODECK_BUILD:-$HOME/build/ferrodeck}
SDK=${ANDROID_HOME:-/opt/android-sdk}
NDK=${ANDROID_NDK_HOME:-$(ls -d "$SDK"/ndk/* | sort -V | tail -1)}
BIN=$(ls -d "$NDK"/toolchains/llvm/prebuilt/linux-*/bin | head -1)
CC=$BIN/aarch64-linux-android29-clang
LIBS=$OUT/app/native-libs/arm64-v8a
PROOT_COMMIT=38186ea; TALLOC=2.4.4
TALLOC_SHA=55e47994018c13743485544e7206780ffbb3c8495e704a99636503e6e77abf59
export CC_aarch64_linux_android=$CC AR_aarch64_linux_android=$BIN/llvm-ar CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$CC
mkdir -p "$LIBS" "$OUT/src"

if [ ! -f "$LIBS/libproot.so" ]; then
  T=$OUT/src/talloc-$TALLOC; P=$OUT/src/proot
  if [ ! -d "$T" ]; then
    curl -fsSL -o "$T.tar.gz" "https://www.samba.org/ftp/talloc/talloc-$TALLOC.tar.gz"
    echo "$TALLOC_SHA  $T.tar.gz" | sha256sum -c --quiet; tar xzf "$T.tar.gz" -C "$OUT/src"
  fi
  [ -d "$P" ] || git clone -q --filter=blob:none https://github.com/termux/proot "$P"
  git -C "$P" checkout -q "$PROOT_COMMIT"
  $CC -O2 -Inative/talloc-shim -I"$T" -c "$T/talloc.c" -o "$OUT/talloc.o"
  $BIN/llvm-ar rcs "$OUT/libtalloc.a" "$OUT/talloc.o"
  make -C "$P/src" -j"$(nproc)" proot CC="$CC" STRIP="$BIN/llvm-strip" OBJCOPY="$BIN/llvm-objcopy" OBJDUMP="$BIN/llvm-objdump" \
    PROOT_UNBUNDLE_LOADER=/unused CPPFLAGS="-D_FILE_OFFSET_BITS=64 -D_GNU_SOURCE -I. -I./ -I$T" \
    LDFLAGS="-L$OUT -ltalloc -Wl,-z,noexecstack,-z,max-page-size=16384" > "$OUT/proot.log" 2>&1 || { tail -20 "$OUT/proot.log"; exit 1; }
  cp "$P/src/loader/loader" "$LIBS/libproot_loader.so"; cp "$P/src/loader/loader-m32" "$LIBS/libproot_loader32.so"
  $BIN/llvm-strip -o "$LIBS/libproot.so" "$P/src/proot"
fi

if [ "${1:-}" = --tools ] || [ ! -f "$LIBS/libcoreutils.so" ]; then
  N=$OUT/native
  tool(){ CARGO_TARGET_DIR=$N/target CARGO_PROFILE_RELEASE_STRIP=true CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_PANIC=abort \
    cargo install --locked --target aarch64-linux-android --root "$N" "$@"; }
  tool ripgrep; tool fd-find --no-default-features; tool brush
  tool coreutils --no-default-features --features feat_os_unix_android
  tool pay-respects; tool sd; tool zoxide; tool jaq; tool eza --no-default-features; tool du-dust
  tool bat --no-default-features --features minimal-application,regex-fancy
  tool xh --no-default-features --features rustls; tool bottom --no-default-features
  for t in rg fd brush coreutils pay-respects sd zoxide jaq eza dust bat xh btm; do cp "$N/bin/$t" "$LIBS/lib$t.so"; done
fi

(cd rust && CARGO_TARGET_DIR=$OUT/rust cargo build --release --lib --target aarch64-linux-android)
cp "$OUT/rust/aarch64-linux-android/release/libferrodeck.so" "$LIBS/"
rustc --edition 2021 --target aarch64-unknown-linux-musl -C linker=rust-lld -C opt-level=s -C panic=abort -C strip=symbols --cfg phone_command \
  rust/src/bin/phone.rs -o "$LIBS/libphone.so"
rustc --edition 2021 --target aarch64-unknown-linux-musl -C linker=rust-lld -C opt-level=s -C panic=abort -C strip=symbols \
  rust/src/bin/pocket.rs -o "$LIBS/libpocket.so"
gradle -q assembleDebug
echo "Built $OUT/app/outputs/apk/debug/app-debug.apk"
