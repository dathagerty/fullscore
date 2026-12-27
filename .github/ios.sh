#!/bin/bash
# Builds the app for a simulated device, "iPad" or "iPhone", starts it, and fails unless it is on
# the screen after a while and does what touching it should. Leaves pictures and what it printed in
# screens/.
set -uo pipefail
kind=$1
mkdir -p screens
app=io.github.dathagerty.fullscore

fail() {
  echo "::error::$1"
  exit 1
}

python3 -m pip install -q --break-system-packages pillow || exit 1
xcodebuild -version
xcodebuild -quiet -project ios/Fullscore.xcodeproj -scheme Fullscore -configuration Release \
  -destination 'generic/platform=iOS Simulator' -derivedDataPath target/xcode build-for-testing || fail "It doesn't build"
bundle=target/xcode/Build/Products/Release-iphonesimulator/Fullscore.app
plutil -p $bundle/Info.plist
ls -l $bundle

device=$(KIND=$kind python3 -c '
import json, os, re, subprocess
runtimes = json.loads(subprocess.check_output(["xcrun", "simctl", "list", "-j", "devices", "available"]))["devices"]
plain = {r: re.search(r"\.iOS-(\d+)-(\d+)$", r) for r in runtimes}  # some are for one new device only
found = [(int(v[1]), int(v[2]), d["name"], d["udid"])
       for r, v in plain.items() if v for d in runtimes[r] if d["name"].startswith(os.environ["KIND"])]
print(max(found)[-1])')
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
# The simulator can stand still for longer than a message is shown, so a test that fails is tried once
# more, and that is said.
# perl's alarm, as a Mac has no timeout command. A test that hangs shows how far it got.
perl -e 'alarm shift; exec @ARGV' 1000 xcodebuild test-without-building -project ios/Fullscore.xcodeproj -scheme Fullscore \
  -configuration Release -destination "id=$device" -derivedDataPath target/xcode -parallel-testing-enabled NO \
  -test-timeouts-enabled YES -default-test-execution-time-allowance 240 -maximum-test-execution-time-allowance 240 \
  -collect-test-diagnostics never -retry-tests-on-failure -test-iterations 2 2>&1 |
  tee "screens/$kind-touch.log" | grep -v 'Checking\|\[MT\]\|Capturing' | cut -c1-300 | head -3000
passed=${PIPESTATUS[0]}
grep "error: -\[" "screens/$kind-touch.log" | sed "s/^/::warning::/"
data=$(xcrun simctl get_app_container "$device" $app data)
ls -l "$data/Documents"
grep -q '"format":"fullscore"' "$data/Documents/"*.fullscore || fail "It didn't keep the score"
grep -q '"format":"fullscore"' "$data/Documents/"*" copy.fullscore" || fail "It didn't save a copy"
# A score touched in Files opens here: that one, and not a copy of it. Files itself is left out, as on
# simulators it often doesn't open folders of apps, but this is how it asks.
copy=$(ls "$data/Documents/"*" copy.fullscore" | head -1)
before=$(ls "$data/Documents" | wc -l)
xcrun simctl openurl "$device" "file://${copy// /%20}" || fail "The simulator doesn't ask to open it"
# It notes down which score is open some seconds after starting, and simulators can be slow to start it.
asked=$SECONDS
while
  sleep 5
  opened=$(grep -o '"open": *"[^"]*"' "$data/Library/Application Support/Fullscore/app.ron")
  [[ $opened != *" copy"* ]] && [ $((SECONDS - asked)) -lt 120 ]
do :; done
echo "Waited $((SECONDS - asked)) s for it to open"
after=$(ls "$data/Documents" | wc -l)
xcrun simctl io "$device" screenshot "screens/$kind-own.png"
# As if another app had it for us.
cat > "$PWD/screens/given.musicxml" <<XML
<score-partwise version="4.0"><work><work-title>Handed over</work-title></work>
<part-list><score-part id="P1"><part-name>Oboe</part-name></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
<note><pitch><step>A</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>
XML
xcrun simctl openurl "$device" "file://$PWD/screens/given.musicxml" || echo "::warning::The simulator hands over no files"
sleep 15
xcrun simctl io "$device" screenshot "screens/$kind-given.png"
ls -l "$data/Documents"
echo "Its own score: $before files before and $after after, $opened"
[[ $opened == *" copy"* ]] || fail "It didn't open its own score when asked"
[ "$after" -eq "$before" ] || fail "It opened a copy of its own score"
[ $passed -eq 0 ] || fail "Touching it on the $kind doesn't do what it should"
xcrun simctl shutdown "$device"
