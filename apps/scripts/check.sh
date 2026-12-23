#!/bin/sh
# Pemeriksaan apps/ yang BISA jalan di mesin ini; yang tidak bisa
# dilaporkan SKIP dengan alasannya, bukan dianggap lulus.
#   sh apps/scripts/check.sh [--smoke]
# --smoke: tambah protocol-smoke melawan gateway lokal (butuh
# ../../target/release/monclaw). Keluar != 0 hanya bila ada FAIL.
set -u
cd "$(dirname "$0")/.." || exit 1
export PATH="$HOME/.cargo/bin:$PATH"
GAGAL=0
ok()   { echo "[ok]   $*"; }
skip() { echo "[skip] $*"; }
fail() { echo "[FAIL] $*"; GAGAL=1; }

# 1. Crate bersama (satu-satunya bagian Rust yang terkompilasi di sini)
if command -v cargo >/dev/null 2>&1; then
  if (cd shared/monclaw-client && cargo test --offline --features ws >/tmp/monclaw-client-test.log 2>&1); then
    ok "monclaw-client cargo test --features ws ($(grep -o '[0-9]* passed' /tmp/monclaw-client-test.log | head -1))"
  else
    fail "monclaw-client cargo test (lihat /tmp/monclaw-client-test.log)"
  fi
else
  skip "cargo tidak ada: monclaw-client tidak diuji"
fi

# 2. UI desktop (logika protokol murni)
if command -v node >/dev/null 2>&1; then
  if node --check desktop/ui/protocol.js && node --check desktop/ui/main.js \
     && node --test desktop/ui/test/protocol.test.mjs >/tmp/monclaw-ui-test.log 2>&1; then
    ok "desktop UI node --check + node --test"
  else
    fail "desktop UI (lihat /tmp/monclaw-ui-test.log)"
  fi
else
  skip "node tidak ada: UI desktop tidak diuji"
fi

# 3. Berkas terstruktur terurai
if command -v python3 >/dev/null 2>&1; then
  if python3 - <<'PY'
import json, plistlib, sys, xml.etree.ElementTree as ET
from pathlib import Path
try:
    import tomllib
except ModuleNotFoundError:
    tomllib = None
akar = Path(".")
galat = []
for pola, muat in [
    ("**/*.json", lambda p: json.loads(p.read_text())),
    ("**/*.xml", lambda p: ET.parse(p)),
    ("**/*.plist", lambda p: plistlib.loads(p.read_bytes())),
]:
    for p in akar.glob(pola):
        if "target" in p.parts or "node_modules" in p.parts:
            continue
        try:
            muat(p)
        except Exception as e:  # noqa: BLE001
            galat.append(f"{p}: {e}")
if tomllib:
    for p in akar.glob("**/*.toml"):
        if "target" in p.parts:
            continue
        try:
            tomllib.loads(p.read_text())
        except Exception as e:  # noqa: BLE001
            galat.append(f"{p}: {e}")
try:
    import yaml
    for p in list(akar.glob("**/*.yml")) + list(akar.glob("**/*.yaml")):
        if "target" in p.parts:
            continue
        try:
            yaml.safe_load(p.read_text())
        except Exception as e:  # noqa: BLE001
            galat.append(f"{p}: {e}")
except ModuleNotFoundError:
    print("PyYAML tidak ada: YAML tidak diperiksa")
for g in galat:
    print(g)
sys.exit(1 if galat else 0)
PY
  then ok "JSON/XML/plist/TOML/YAML terurai"; else fail "berkas terstruktur rusak"; fi
else
  skip "python3 tidak ada: berkas terstruktur tidak diperiksa"
fi

# 4. Toolchain platform: laporkan apa adanya
command -v java >/dev/null 2>&1 && command -v gradle >/dev/null 2>&1 \
  && ok "java+gradle ada (build Android: scripts/build-android.sh)" \
  || skip "Android tidak dikompilasi: java/gradle/Android SDK tidak lengkap di mesin ini"
command -v xcodebuild >/dev/null 2>&1 \
  && ok "xcodebuild ada (build iOS: scripts/build-ios.sh)" \
  || skip "iOS tidak dikompilasi: butuh macOS + Xcode"
if command -v pkg-config >/dev/null 2>&1 && pkg-config --exists webkit2gtk-4.1 2>/dev/null; then
  ok "webkit2gtk ada (build desktop: scripts/build-desktop.sh)"
else
  skip "Tauri tidak dikompilasi: webkit2gtk-4.1 tidak ada (Linux) / bukan macOS/Windows siap"
fi

# 5. Smoke protokol opsional melawan gateway sungguhan
if [ "${1:-}" = "--smoke" ]; then
  if [ -x ../target/release/monclaw ] && command -v node >/dev/null 2>&1; then
    if node control-ui-test/protocol-smoke.mjs --gateway-bin ../target/release/monclaw; then
      ok "protocol-smoke melawan gateway lokal"
    else
      fail "protocol-smoke"
    fi
  else
    skip "protocol-smoke: ../target/release/monclaw tidak ada"
  fi
fi

[ "$GAGAL" -eq 0 ] && echo "check selesai: tidak ada FAIL (SKIP bukan lulus)" \
  || echo "check selesai: ADA FAIL"
exit "$GAGAL"
