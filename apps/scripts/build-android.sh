#!/bin/sh
# Build MonClaw Android (debug APK + unit test). Butuh JDK 17 +
# Android SDK; gradle wrapper dibuat bila belum ada.
set -eu
cd "$(dirname "$0")/../android"
command -v java >/dev/null 2>&1 || { echo "java tidak ada: pasang JDK 17"; exit 1; }
[ -n "${ANDROID_HOME:-}${ANDROID_SDK_ROOT:-}" ] || {
  echo "ANDROID_HOME/ANDROID_SDK_ROOT kosong: pasang Android SDK (Android Studio)"; exit 1; }
if [ ! -x ./gradlew ]; then
  command -v gradle >/dev/null 2>&1 || {
    echo "gradlew belum ada dan gradle tidak terpasang."
    echo "Buka folder ini di Android Studio (ia membuat wrapper) atau pasang Gradle lalu: gradle wrapper"
    exit 1; }
  gradle wrapper
fi
./gradlew testDebugUnitTest assembleDebug
echo "APK: app/build/outputs/apk/debug/app-debug.apk"
