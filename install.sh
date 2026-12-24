#!/bin/sh
# Instal MonClaw (Linux/macOS).
#   curl -fsSL https://raw.githubusercontent.com/bromanprjkt/monclaw/main/install.sh | sh
# Opsi lingkungan:
#   MONCLAW_VERSION=v0.1.0        versi tertentu (default: rilis terbaru)
#   MONCLAW_INSTALL_DIR=~/bin     direktori tujuan (default: ~/.local/bin)
set -eu

REPO="bromanprjkt/monclaw"
INSTALL_DIR="${MONCLAW_INSTALL_DIR:-$HOME/.local/bin}"

os="$(uname -s)"
arch="$(uname -m)"
case "$os" in
  Linux)  platform="unknown-linux-gnu" ;;
  Darwin) platform="apple-darwin" ;;
  *) echo "Sistem operasi tidak didukung: $os" >&2; exit 1 ;;
esac
case "$arch" in
  x86_64|amd64)  cpu="x86_64" ;;
  arm64|aarch64) cpu="aarch64" ;;
  *) echo "Arsitektur tidak didukung: $arch" >&2; exit 1 ;;
esac
target="${cpu}-${platform}"

version="${MONCLAW_VERSION:-}"
if [ -z "$version" ]; then
  version="$(curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" \
    | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
fi
if [ -z "$version" ]; then
  echo "Tidak dapat menentukan versi rilis terbaru." >&2
  exit 1
fi
case "$version" in v*) ;; *) version="v${version}" ;; esac

archive="monclaw-${version}-${target}.tar.gz"
base="https://github.com/${REPO}/releases/download/${version}"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

echo "Mengunduh MonClaw ${version} (${target})..."
curl -fL --progress-bar -o "$tmp/$archive" "$base/$archive"

if curl -fsSL -o "$tmp/$archive.sha256" "$base/$archive.sha256" 2>/dev/null; then
  echo "Memverifikasi checksum..."
  (cd "$tmp" && \
    if command -v sha256sum >/dev/null 2>&1; then sha256sum -c "$archive.sha256";
    else shasum -a 256 -c "$archive.sha256"; fi)
fi

daemon_jalan=0
if [ -x "$INSTALL_DIR/monclaw" ] && "$INSTALL_DIR/monclaw" daemon status --json 2>/dev/null | grep -q '"running": true'; then
  daemon_jalan=1
fi

tar -xzf "$tmp/$archive" -C "$tmp"
mkdir -p "$INSTALL_DIR"
install -m 0755 "$tmp/monclaw" "$INSTALL_DIR/monclaw"

echo "MonClaw ${version} terpasang di $INSTALL_DIR/monclaw"
case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *) echo "Tambahkan $INSTALL_DIR ke PATH, lalu jalankan: monclaw setup" ;;
esac
"$INSTALL_DIR/monclaw" --help >/dev/null 2>&1 || true
if [ "$daemon_jalan" = 1 ]; then
  echo "Merestart daemon agar memakai versi baru..."
  "$INSTALL_DIR/monclaw" daemon restart || echo "Restart daemon gagal; jalankan: monclaw daemon restart" >&2
fi
echo "Mulai dengan: monclaw setup"
