#!/bin/bash
# Builds Fullscore for the iPad or iPhone connected to this Mac, installs it and starts it.
# Needs Xcode, signed in with an Apple ID, and Rust. With several teams or devices, choose with
# TEAM=ABCDE12345 or DEVICE="name of the iPad" in front.
set -euo pipefail
cd "$(dirname "$0")/.."

stop() {
  printf '\n%s\n' "$@" >&2
  exit 1
}

[ "$(uname -s)" = Darwin ] || stop "This needs a Mac: only Xcode can build for an iPad."
xcodebuild -version >/dev/null 2>&1 || stop "Install Xcode from the App Store and open it once. If it is there already, run:" \
  "  sudo xcode-select -s /Applications/Xcode.app"
export PATH="$HOME/.cargo/bin:$PATH"
command -v rustup >/dev/null || stop "Install Rust from https://rustup.rs, then run this again."
rustup target add aarch64-apple-ios

# The device
list=$(mktemp)
trap 'rm -f "$list"' EXIT
xcrun devicectl list devices --json-output "$list" >/dev/null
device=$(WANT=${DEVICE:-} python3 - "$list" <<'PY'
import json, os, sys

want = os.environ["WANT"]
found = []
for d in json.load(open(sys.argv[1]))["result"]["devices"]:
    kind, link = d.get("hardwareProperties", {}), d.get("connectionProperties", {})
    name = d.get("deviceProperties", {}).get("name", "?")
    if kind.get("deviceType") not in ("iPad", "iPhone") or (want and want != name):
        continue
    if link.get("pairingState") == "paired" and link.get("tunnelState") != "unavailable":
        found.append((name, kind["udid"]))
if len(found) > 1:
    names = ", ".join(n for n, _ in found)
    sys.exit(f"Several devices are connected: {names}. Put DEVICE=\"its name\" in front.")
if found:
    print(found[0][1])
PY
)
[ -n "$device" ] || stop "No iPad or iPhone is ready. Connect it with a cable, unlock it and tap Trust." \
  "Then turn on Settings > Privacy & Security > Developer Mode on it, which restarts it." \
  "Developer Mode only shows once Xcode has seen the device: open Xcode's Window > Devices and Simulators."

# Who signs it
teams=$(defaults read com.apple.dt.Xcode IDEProvisioningTeamByIdentifier 2>/dev/null | sed -n 's/.*teamID = "\{0,1\}\([A-Z0-9]*\)"\{0,1\};.*/\1/p' | sort -u)
team=${TEAM:-$teams}
[ -n "$team" ] || stop "Sign in to Xcode with an Apple ID: Xcode > Settings > Apple Accounts. A free one will do."
[ "$(wc -w <<<"$team")" -eq 1 ] || stop "You belong to several teams:" "$team" "Put TEAM= and one of them in front."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
xcodebuild -quiet -project ios/Fullscore.xcodeproj -scheme Fullscore -configuration Release -destination "id=$device" \
  -derivedDataPath target/xcode -allowProvisioningUpdates DEVELOPMENT_TEAM="$team" MARKETING_VERSION="$version" build ||
  stop "Xcode couldn't build it. If the lines above are about signing, open ios/Fullscore.xcodeproj, choose your team under" \
    "Signing & Capabilities, and press Run there."
xcrun devicectl device install app --device "$device" target/xcode/Build/Products/Release-iphoneos/Fullscore.app
xcrun devicectl device process launch --device "$device" io.github.dathagerty.fullscore || stop "It is installed, but didn't start." \
  "The first time, allow it on the device: Settings > General > VPN & Device Management > your Apple ID > Trust."
