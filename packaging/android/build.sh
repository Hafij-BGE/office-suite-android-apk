#!/usr/bin/env bash
# Build standalone Office Suite Android APKs (Writer, Slides, Sheets).
#
#   packaging/android/build.sh [debug|release] [writer|slides|sheets|all]
#
# Needs: the Android NDK (ANDROID_NDK_HOME) and SDK (ANDROID_HOME, with platform 35),
# `cargo install cargo-ndk`, the Rust targets (`rustup target add aarch64-linux-android`), a JDK 17+
# and Gradle 8.9 or later (`gradle`, or GRADLE=/path/to/gradle).
#
# WORDCRAFT_ANDROID_ABIS picks the CPUs (default arm64-v8a). A release build is signed with
# WORDCRAFT_KEYSTORE (and WORDCRAFT_KEYSTORE_PASSWORD, WORDCRAFT_KEY_ALIAS,
# WORDCRAFT_KEY_PASSWORD) when set, else with the debug key.
# Output: $DIST/Office{Writer,Slides,Sheets}-<version>-android-<mode>.apk
set -euo pipefail
WORDCRAFT_VERSION="${WORDCRAFT_VERSION:-$(tr -d '[:space:]' < "$(dirname "$0")/VERSION")}"
export WORDCRAFT_VERSION
. "$(dirname "$0")/../env.sh"

MODE="${1:-debug}"
TARGET_APP="${2:-all}"
case "$MODE" in
  debug) MODE_CAP=Debug ;;
  release) MODE_CAP=Release ;;
  *) echo "usage: $0 [debug|release] [writer|slides|sheets|all]" >&2; exit 2 ;;
esac
case "$TARGET_APP" in
  writer|slides|sheets) APPS=("$TARGET_APP") ;;
  all) APPS=(writer slides sheets) ;;
  *) echo "usage: $0 [debug|release] [writer|slides|sheets|all]" >&2; exit 2 ;;
esac
: "${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to the Android NDK}"
: "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"

HERE="$ROOT/packaging/android"
OUT="$HERE/app/build/rust"

targets=()
for abi in ${WORDCRAFT_ANDROID_ABIS:-arm64-v8a}; do
  targets+=(-t "$abi")
done

echo "sdk.dir=$ANDROID_HOME" > "$HERE/local.properties"

for app in "${APPS[@]}"; do
  case "$app" in
    writer) FEATURE=single-writer; FLAVOR_CAP=Writer; LABEL=OfficeWriter ;;
    slides) FEATURE=single-slides; FLAVOR_CAP=Slides; LABEL=OfficeSlides ;;
    sheets) FEATURE=single-sheets; FLAVOR_CAP=Sheets; LABEL=OfficeSheets ;;
  esac

  rm -rf "$HERE/app/build"
  mkdir -p "$OUT/jniLibs"

  (cd "$ROOT" && CARGO_PROFILE_RELEASE_STRIP=symbols cargo ndk "${targets[@]}" -P 26 -o "$OUT/jniLibs" build -p wordcraft-android --release --features "$FEATURE")
  (cd "$HERE" && "${GRADLE:-gradle}" --no-daemon -q "assemble${FLAVOR_CAP}${MODE_CAP}" -PwordcraftVersion="$VERSION")

  APK="$HERE/app/build/outputs/apk/$app/$MODE/app-$app-$MODE.apk"
  DEST="$DIST/${LABEL}-${VERSION}-android-${MODE}.apk"
  cp "$APK" "$DEST"
  echo "$DEST"
done
