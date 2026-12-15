#!/bin/bash
# Xcode "Build Rust" phase: compiles the crate at the repository root as a static library for the
# SDK Xcode is building (device or simulator) and configuration (Debug -> cargo dev profile,
# Release -> cargo release), then places it at $BUILT_PRODUCTS_DIR/libmantracks.a, which the
# target links. Runs every build; cargo makes it a no-op when nothing changed.
set -euo pipefail

ROOT="$(cd "$PROJECT_DIR/.." && pwd)"
LIB=libmantracks.a

case "$PLATFORM_NAME" in
  iphoneos) RUST_TARGET=aarch64-apple-ios ;;
  iphonesimulator) RUST_TARGET=aarch64-apple-ios-sim ;;
  *) echo "error: build-rust.sh: unsupported platform '$PLATFORM_NAME'" >&2; exit 1 ;;
esac

case "$CONFIGURATION" in
  Release) PROFILE_DIR=release; PROFILE_ARGS=(--release) ;;
  *) PROFILE_DIR=debug; PROFILE_ARGS=() ;;
esac

# Xcode runs scripts with a minimal PATH; find cargo (rustup, Nix, Homebrew).
export PATH="$HOME/.cargo/bin:/run/current-system/sw/bin:/etc/profiles/per-user/$USER/bin:/nix/var/nix/profiles/default/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
if ! command -v cargo >/dev/null 2>&1; then
  echo "error: build-rust.sh: cargo not found on PATH ($PATH)" >&2
  exit 1
fi

# Xcode exports iOS SDK settings (SDKROOT, CC, LD, ...) that break host-side build scripts, so
# cargo runs in a clean environment with only what it needs.
env -i \
  HOME="$HOME" USER="$USER" PATH="$PATH" TERM=dumb CARGO_TERM_COLOR=never \
  DEVELOPER_DIR="$DEVELOPER_DIR" \
  IPHONEOS_DEPLOYMENT_TARGET="$IPHONEOS_DEPLOYMENT_TARGET" \
  ${CARGO_TARGET_DIR:+CARGO_TARGET_DIR="$CARGO_TARGET_DIR"} \
  cargo rustc --manifest-path "$ROOT/Cargo.toml" --lib --crate-type staticlib \
    --target "$RUST_TARGET" ${PROFILE_ARGS[@]+"${PROFILE_ARGS[@]}"}

SRC="${CARGO_TARGET_DIR:-$ROOT/target}/$RUST_TARGET/$PROFILE_DIR/$LIB"
DEST="$BUILT_PRODUCTS_DIR/$LIB"
mkdir -p "$BUILT_PRODUCTS_DIR"
# Copy only when cargo produced a new library, so Xcode relinks exactly when Rust changed.
# `cp -c` clones on APFS (instant, no extra space); `-p` keeps the mtime for the comparison.
if [ ! -f "$DEST" ] || [ "$SRC" -nt "$DEST" ] || [ "$DEST" -nt "$SRC" ]; then
  rm -f "$DEST"
  cp -c -p "$SRC" "$DEST" 2>/dev/null || cp -p "$SRC" "$DEST"
fi
