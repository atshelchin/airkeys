#!/bin/bash
# The protections airkeys.app names, as the Android app carries them out, checked on an
# emulator or phone with a debug build installed. The core's side is in core/app/tests/flows.rs
# (the protection_* tests).
#
#   ANDROID_SERIAL=emulator-5554 app-android/scripts/check-protections.sh [app-debug.apk]
#   app-android/scripts/check-protections.sh --package [app-debug.apk]   (no device: the package only)
#
# The app is installed afresh (the one already there is removed) and the device is taken
# offline (airplane mode, Wi-Fi and Bluetooth off).
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
PACKAGE_ONLY=0
if [ "${1:-}" = --package ]; then PACKAGE_ONLY=1; shift; fi
APK=${1:-$HERE/../Airkeys/app/build/outputs/apk/debug/app-debug.apk}
SDK=${ANDROID_HOME:-$HOME/Library/Android/sdk}
AAPT=$(ls -d "$SDK"/build-tools/*/ | sort -V | tail -1)aapt2
PHRASE_WORD=abandon
UI=$(mktemp -d)
failures=0
ok() { echo "  ok  $1"; }
fail() { echo "FAIL  $1"; failures=$((failures + 1)); }

texts() { adb shell uiautomator dump /sdcard/ui.xml >/dev/null 2>&1; adb shell cat /sdcard/ui.xml > "$UI/ui.xml"; }
waitfor() {
	for _ in $(seq 40); do texts; grep -qF -- "\"$1\"" "$UI/ui.xml" && return 0; sleep 0.5; done
	echo "not on screen: $1" >&2; exit 1
}
tap() {
	waitfor "$1"
	adb shell input tap $(python3 - "$UI/ui.xml" "$1" <<'PY'
import re, sys
for node in re.findall(r'<node [^>]*>', open(sys.argv[1]).read()):
    if sys.argv[2] in (re.search(r'text="([^"]*)"', node).group(1), re.search(r'content-desc="([^"]*)"', node).group(1)):
        b = list(map(int, re.findall(r'\d+', re.search(r'bounds="([^"]*)"', node).group(1))))
        print((b[0] + b[2]) // 2, (b[1] + b[3]) // 2); break
PY
)
}
# the share of non-black pixels in a screenshot: 0 when the window is FLAG_SECURE
lit() { adb exec-out screencap -p > "$UI/shot.png"; python3 - "$UI/shot.png" <<'PY'
import struct, sys, zlib
data = open(sys.argv[1], 'rb').read()
# a secure window may give no picture at all: nothing to see
if data[:8] != b'\x89PNG\r\n\x1a\n' or len(data) < 26: print(0); sys.exit()
w, h, depth, ctype = struct.unpack('>IIBB', data[16:26])
raw = b''.join(data[i + 8:i + 8 + struct.unpack('>I', data[i:i + 4])[0]] for i in [p for p in range(8, len(data)) if data[p + 4:p + 8] == b'IDAT'])
px = zlib.decompress(raw)
# non-zero bytes after removing each row's filter byte: any colour at all
bpp = {6: 4, 2: 3}[ctype]
rows = [px[r * (w * bpp + 1) + 1:(r + 1) * (w * bpp + 1)] for r in range(h)]
print(sum(1 for row in rows if any(row[i] or row[i + 1] or row[i + 2] for i in range(0, len(row), bpp * 8))))
PY
}

echo "Nothing stored (the package)"
perms=$("$AAPT" dump permissions "$APK")
if echo "$perms" | grep -q "android.permission.INTERNET"; then fail "the app asks for INTERNET"; else ok "no INTERNET permission"; fi
backup=$("$AAPT" dump xmltree --file AndroidManifest.xml "$APK" | grep -A0 "allowBackup" || true)
if echo "$backup" | grep -q "=false\|(0x0)"; then ok "backups off (allowBackup=false)"; else fail "backups not turned off: $backup"; fi

if [ "$PACKAGE_ONLY" = 1 ]; then
	[ "$failures" -eq 0 ] && exit 0 || { echo "$failures check(s) failed"; exit 1; }
fi

echo "Private screens"
# a freshly booted device takes a moment before it installs anything
until adb shell pm path android >/dev/null 2>&1; do sleep 1; done
# a clean install: what is found in the app's data afterwards was written by this build
adb uninstall app.airkeys >/dev/null 2>&1 || true
adb install "$APK" | tail -1
adb shell cmd connectivity airplane-mode enable
adb shell svc wifi disable
adb shell cmd bluetooth_manager disable >/dev/null 2>&1 || true  # an emulator may have none
adb shell settings put global wifi_scan_always_enabled 0
adb shell pm grant app.airkeys android.permission.CAMERA
# the screen on and unlocked (a device without a lock code)
adb shell input keyevent KEYCODE_WAKEUP
adb shell wm dismiss-keyguard
adb shell svc power stayon true
adb shell cmd locale set-app-locales app.airkeys --locales en-US
adb shell am force-stop app.airkeys
adb shell am start -n app.airkeys/.MainActivity >/dev/null
waitfor "Enter recovery phrase"
sleep 1
[ "$(lit)" -gt 0 ] && ok "the welcome screen can be captured (the check sees a picture)" || fail "even the welcome screen captures black"
tap "Enter recovery phrase"
sleep 1.5
[ "$(lit)" -eq 0 ] && ok "the phrase screen captures black (FLAG_SECURE)" || fail "the phrase screen can be captured"
# the field is focused: what the keyboard was told
options=$(adb shell dumpsys input_method | grep -o "imeOptions=0x[0-9a-f]*" | tail -1 | cut -d= -f2)
if [ -n "$options" ] && (( options & 0x1000000 )); then
	ok "keyboards are asked not to learn it (IME_FLAG_NO_PERSONALIZED_LEARNING, imeOptions=$options)"
else
	fail "the keyboard may learn the phrase (imeOptions=${options:-none})"
fi
for _ in $(seq 11); do adb shell input text "aban%s"; done
adb shell input text about
sleep 1
if adb shell dumpsys input_method | grep -q mInputShown=true; then adb shell input keyevent KEYCODE_BACK; fi
tap "Continue"
waitfor "Open wallet"
sleep 1
[ "$(lit)" -eq 0 ] && ok "the passphrase screen captures black" || fail "the passphrase screen can be captured"
tap "Open wallet"
waitfor "Scan request"
sleep 1
[ "$(lit)" -gt 0 ] && ok "the home screen (addresses only) can be captured" || fail "the home screen captures black"
tap "Close wallet"
waitfor "Enter recovery phrase"

echo "Nothing stored (the phone)"
files=$(adb shell run-as app.airkeys find . -type f 2>/dev/null || true)
echo "$files" | sed 's/^/        /'
held=$(adb shell run-as app.airkeys grep -rl "$PHRASE_WORD" . 2>/dev/null || true)
[ -z "$held" ] && ok "no file in the app's data holds the phrase" || fail "the phrase is in: $held"

rm -rf "$UI"
echo
[ "$failures" -eq 0 ] && echo "all checks passed" || { echo "$failures check(s) failed"; exit 1; }
