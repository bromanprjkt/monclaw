#!/bin/sh
# Build MonClaw Desktop (Tauri v2). Preflight dulu; gagal jelas
# bila prasyarat OS belum ada, bukan gagal di tengah kompilasi.
set -eu
cd "$(dirname "$0")/../desktop"
export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null 2>&1 || { echo "cargo tidak ada: pasang Rust (rustup)"; exit 1; }
case "$(uname -s)" in
  Linux)
    pkg-config --exists webkit2gtk-4.1 2>/dev/null || {
      echo "webkit2gtk-4.1 tidak ada. Debian/Ubuntu:"
      echo "  sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev"
      exit 1; } ;;
  Darwin)
    xcode-select -p >/dev/null 2>&1 || { echo "Xcode CLT tidak ada: xcode-select --install"; exit 1; } ;;
  *)
    echo "OS $(uname -s): di Windows butuh MSVC + WebView2; lihat docs Tauri v2"; exit 1 ;;
esac
if cargo tauri --version >/dev/null 2>&1; then
  cargo tauri build
else
  echo "tauri-cli tidak ada: cargo install tauri-cli --version '^2'"
  echo "Alternatif tanpa bundling: cargo build --manifest-path src-tauri/Cargo.toml"
  exit 1
fi
