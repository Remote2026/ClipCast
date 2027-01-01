#!/usr/bin/env bash
# Build a universal (Apple Silicon + Intel) macOS .app from a Linux host.
#
# The binary is linked against a macOS SDK with LLVM's ld64.lld, the two slices
# are merged with llvm-lipo, the bundle is assembled by hand and ad-hoc signed
# with rcodesign. The result runs on macOS but is NOT notarized, so the first
# launch needs Gatekeeper approval (right click -> Open, or xattr -dr).
# A notarized .dmg must be produced on a macOS host.
#
# Usage: scripts/cross-compile/macos.sh
# Environment:
#   MACOS_SDK      macOS SDK path (default ~/macsdk/MacOSX26.1.sdk)
#   MACOS_SDK_URL  SDK tarball to download when MACOS_SDK is missing
#   NPM_INSTALL=0  skip npm ci
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
TOOLCHAIN="$ROOT/scripts/cross-compile/toolchain"
SDK="${MACOS_SDK:-$HOME/macsdk/MacOSX26.1.sdk}"
SDK_URL="${MACOS_SDK_URL:-https://github.com/joseluisq/macosx-sdks/releases/download/26.1/MacOSX26.1.sdk.tar.xz}"
OUT="$ROOT/src-tauri/target/macos-bundle"
TARGETS=(x86_64-apple-darwin aarch64-apple-darwin)

fail() { echo "error: $*" >&2; exit 1; }

command -v cargo >/dev/null || fail "cargo not found (install Rust: https://rustup.rs)"
command -v npm >/dev/null || fail "npm not found"
command -v clang >/dev/null || fail "clang not found (Debian/Ubuntu: sudo apt install clang lld llvm)"

LD64_LLD="$(command -v ld64.lld || command -v ld64.lld-19 || true)"
[ -n "$LD64_LLD" ] || fail "ld64.lld not found (Debian/Ubuntu: sudo apt install lld llvm)"
LIPO="$(command -v llvm-lipo || command -v llvm-lipo-19 || true)"
[ -n "$LIPO" ] || fail "llvm-lipo not found (Debian/Ubuntu: sudo apt install llvm)"

if [ ! -d "$SDK" ]; then
  echo "==> downloading macOS SDK to $SDK"
  tmp="$(mktemp -d)"
  curl -fL --retry 3 -o "$tmp/sdk.tar.xz" "$SDK_URL"
  mkdir -p "$(dirname "$SDK")"
  tar xJf "$tmp/sdk.tar.xz" -C "$(dirname "$SDK")"
  rm -rf "$tmp"
fi

for t in "${TARGETS[@]}"; do
  rustup target list --installed | grep -qx "$t" || rustup target add "$t"
done

cd "$ROOT"
if [ "${NPM_INSTALL:-1}" != "0" ]; then
  npm ci --no-audit --no-fund || npm ci --no-audit --no-fund --allow-remote=all
fi
npm run build

export DARWIN_SDK="$SDK"
export LD64_LLD

build_arch() {
  local target="$1" arch="$2"
  echo "==> building $target"
  env \
    SDKROOT="$SDK" \
    DARWIN_ARCH="$arch" \
    "CARGO_TARGET_$(echo "$target" | tr 'a-z-' 'A-Z_')_LINKER=$TOOLCHAIN/darwin-ld" \
    "CC_$(echo "$target" | tr '-' '_')=$TOOLCHAIN/darwin-cc" \
    "CXX_$(echo "$target" | tr '-' '_')=$TOOLCHAIN/darwin-cc" \
    cargo build --release --manifest-path src-tauri/Cargo.toml \
      --target "$target" --features tauri/custom-protocol --bin clipcast
}

build_arch x86_64-apple-darwin x86_64
build_arch aarch64-apple-darwin aarch64

read -r NAME VERSION IDENTIFIER < <(
  node -e 'const c=require("./src-tauri/tauri.conf.json");console.log([c.productName,c.version,c.identifier].join(" "))'
)
APP="$OUT/$NAME.app"

echo "==> assembling $APP"
rm -rf "$OUT"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
"$LIPO" -create -output "$APP/Contents/MacOS/clipcast" \
  "$ROOT/src-tauri/target/x86_64-apple-darwin/release/clipcast" \
  "$ROOT/src-tauri/target/aarch64-apple-darwin/release/clipcast"
chmod +x "$APP/Contents/MacOS/clipcast"
cp "$ROOT/src-tauri/icons/icon.icns" "$APP/Contents/Resources/icon.icns"
printf 'APPL????' >"$APP/Contents/PkgInfo"
cat >"$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>$NAME</string>
  <key>CFBundleExecutable</key>
  <string>clipcast</string>
  <key>CFBundleIconFile</key>
  <string>icon.icns</string>
  <key>CFBundleIdentifier</key>
  <string>$IDENTIFIER</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>$NAME</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>$VERSION</string>
  <key>CFBundleVersion</key>
  <string>$VERSION</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.utilities</string>
  <key>LSMinimumSystemVersion</key>
  <string>10.13</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
</dict>
</plist>
PLIST

if command -v rcodesign >/dev/null; then
  echo "==> ad-hoc signing (arm64 binaries do not run unsigned)"
  rcodesign sign "$APP"
else
  echo "warning: rcodesign not found, the bundle is unsigned and will not start on Apple Silicon" >&2
  echo "         install it from https://github.com/indygreg/apple-platform-rs/releases" >&2
fi

ZIP="$OUT/$NAME-$VERSION-macos-universal.app.zip"
(cd "$OUT" && zip -qry "$ZIP" "$NAME.app")

echo
echo "artifact: $ZIP"
