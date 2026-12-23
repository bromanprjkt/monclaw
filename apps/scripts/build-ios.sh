#!/bin/sh
# Build MonClaw iOS tanpa signing (simulator) + tes protokol.
# Butuh macOS + Xcode (+ XcodeGen untuk proyek app).
set -eu
cd "$(dirname "$0")/../ios"
[ "$(uname -s)" = "Darwin" ] || { echo "iOS hanya bisa dibangun di macOS + Xcode"; exit 1; }
command -v xcodebuild >/dev/null 2>&1 || { echo "xcodebuild tidak ada: pasang Xcode"; exit 1; }
swift test
if command -v xcodegen >/dev/null 2>&1; then
  xcodegen generate
  xcodebuild -project MonClaw.xcodeproj -scheme MonClaw \
    -destination 'generic/platform=iOS Simulator' \
    CODE_SIGNING_ALLOWED=NO build
else
  echo "xcodegen tidak ada (brew install xcodegen); swift test di atas tetap jalan."
  echo "Tanpa XcodeGen: buat proyek app di Xcode dan tambahkan Sources/."
  exit 1
fi
