#!/usr/bin/env bash
# Phase 2.1: build the dev hot-reload bundle (.so) the maintainer picks in
# Lab Toolchain from Downloads. Same generated native.c as Lab dev
# build, probe macro differs so the reload verdict can prove new
# native code is running. Output: build/lab-reload/liblaghuapp.so
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$HOME/workspace/tools/jdk/jdk-21.0.12.1+1/bin:$PATH"
SDK="$HOME/workspace/tools/android-sdk"
NDK="$SDK/ndk/28.2.13676358"
CLANG="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android29-clang"
STRIP="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip"
GEN="build/lab-reload-gen"; OUT="build/lab-reload"
cargo build --release --quiet
rm -rf "$GEN" "$OUT"; mkdir -p "$OUT"
./target/release/laghu build --dev examples/lab.laghu -o "$GEN" > "$OUT/build-report.txt"
SRCS=("$GEN/native.c")
for extra in "$GEN"/*.c; do [ "$extra" = "$GEN/native.c" ] || SRCS+=("$extra"); done
for rs in "$GEN"/*.rs; do
  [ -e "$rs" ] || continue
  base="$(basename "$rs" .rs)"
  rustc --edition=2021 --target aarch64-linux-android -O -C panic=abort \
    -C strip=symbols --crate-type staticlib "$rs" -o "$OUT/lib${base}.a"
  SRCS+=("$OUT/lib${base}.a")
done
"$CLANG" -shared -fPIC -O2 -DLAGHU_RELOAD_PROBE=reload-probe-v2 \
  -o "$OUT/liblaghuapp.so" "${SRCS[@]}" -ldl
"$STRIP" "$OUT/liblaghuapp.so"
file "$OUT/liblaghuapp.so"; ls -l "$OUT/liblaghuapp.so"; sha256sum "$OUT/liblaghuapp.so"
