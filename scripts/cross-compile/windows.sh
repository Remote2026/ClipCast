#!/usr/bin/env bash
# Build the Windows x64 executable and NSIS installer from a Linux host.
#
# Usage: scripts/cross-compile/windows.sh [--bundles nsis,msi]
# Environment: BUNDLES (default "nsis"), NPM_INSTALL=0 to skip npm ci
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
TARGET="x86_64-pc-windows-msvc"
BUNDLES="${BUNDLES:-nsis}"

while [ $# -gt 0 ]; do
  case "$1" in
    --bundles)
      BUNDLES="$2"
      shift 2
      ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

fail() { echo "error: $*" >&2; exit 1; }

command -v cargo >/dev/null || fail "cargo not found (install Rust: https://rustup.rs)"
command -v npm >/dev/null || fail "npm not found"
command -v makensis >/dev/null || fail "makensis not found (Debian/Ubuntu: sudo apt install nsis)"

# tauri-cli aborts with "Can't detect any appindicator library" when the tray
# feature is enabled, even for a Windows target.
pkg-config --exists ayatana-appindicator3-0.1 2>/dev/null ||
  pkg-config --exists appindicator3-0.1 2>/dev/null ||
  fail "libayatana-appindicator3-dev not found (Debian/Ubuntu: sudo apt install libayatana-appindicator3-dev)"

rustup target list --installed | grep -qx "$TARGET" || rustup target add "$TARGET"
command -v cargo-xwin >/dev/null || cargo install cargo-xwin --locked

cd "$ROOT"
if [ "${NPM_INSTALL:-1}" != "0" ]; then
  npm ci --no-audit --no-fund || npm ci --no-audit --no-fund --allow-remote=all
fi

npx tauri build --runner cargo-xwin --target "$TARGET" --bundles "$BUNDLES"

echo
echo "artifacts:"
find "src-tauri/target/$TARGET/release" -maxdepth 1 -name '*.exe' -print
find "src-tauri/target/$TARGET/release/bundle" -name '*.exe' -print 2>/dev/null || true
