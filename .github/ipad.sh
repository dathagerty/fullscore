#!/bin/bash
# Builds the app for a simulated iPad and iPhone, starts it on each, and fails unless it is on the
# screen after a while. Leaves pictures and what it printed in screens/.
set -uo pipefail
mkdir -p screens
app=io.github.dathagerty.fullscore

fail() {
  echo "::error::$1"
  exit 1
}

python3 -m pip install -q --break-system-packages pillow || exit 1
xcodebuild -version
xcodebuild -quiet -project ios/Fullscore.xcodeproj -scheme Fullscore -configuration Release \
  -destination 'generic/platform=iOS Simulator' -derivedDataPath target/xcode build || fail "It doesn't build"
bundle=target/xcode/Build/Products/Release-iphonesimulator/Fullscore.app
plutil -p $bundle/Info.plist
ls -l $bundle

try() {
  kind=$1
  device=$(KIND=$kind python3 -c '
import json, os, subprocess
runtimes = json.loads(subprocess.check_output(["xcrun", "simctl", "list", "-j", "devices", "available"]))["devices"]
found = [(tuple(map(int, r.rsplit("iOS-", 1)[1].split("-"))), d["name"], d["udid"])
         for r, ds in runtimes.items() if "iOS-" in r for d in ds if d["name"].startswith(os.environ["KIND"])]
print(max(found)[2])')
  xcrun simctl list devices | grep "$device"
  xcrun simctl bootstatus "$device" -b >/dev/null || fail "The simulated $kind doesn't start"
  xcrun simctl install "$device" $bundle || fail "It doesn't install on the $kind"
  xcrun simctl launch --stdout="$PWD/screens/$kind.log" --stderr="$PWD/screens/$kind.log" "$device" $app || fail "It doesn't launch on the $kind"
  sleep 25
  xcrun simctl io "$device" screenshot "screens/$kind.png"
  cat "screens/$kind.log"
  python3 .github/drawn.py "screens/$kind.png"
  drawn=$?
  # Not in a pipe: grep -q stops reading early, which pipefail takes for a failure.
  running=$(xcrun simctl spawn "$device" launchctl list)
  if ! grep -q "$app" <<<"$running"; then
    report=$(find ~/Library/Logs/DiagnosticReports -iname 'fullscore*' 2>/dev/null | sort | tail -1)
    [ -z "$report" ] || head -c 9000 "$report"
    xcrun simctl spawn "$device" log show --last 2m --style compact --predicate 'process == "Fullscore"' | tail -60
    fail "It stopped by itself on the $kind"
  fi
  [ $drawn -eq 0 ] || fail "It isn't on the screen of the $kind"
  # Leaving it is when it saves.
  xcrun simctl launch "$device" com.apple.Preferences >/dev/null
  sleep 5
  ls -l "$(xcrun simctl get_app_container "$device" $app data)/Library/Application Support/Fullscore/app.ron" || fail "It kept nothing"
  xcrun simctl shutdown "$device"
}

# Each by itself, so that one failing still shows how the other does.
bad=0
for kind in iPad iPhone; do
  (try $kind) || bad=1
done
exit $bad
