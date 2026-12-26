#!/bin/bash
# Installs what tools/package.sh made, starts it as installed, and fails unless it is still running
# and on the screen after a while. Leaves pictures of the screen and what it printed in screens/.
set -uo pipefail
mkdir -p screens
python=$(command -v python3 || command -v python)
$python -m pip install -q --break-system-packages pillow || exit 1

fail() {
  echo "::error::$1"
  exit 1
}

picture() {
  case $RUNNER_OS in
  macOS) screencapture -x "$1" ;;
  Windows)
    powershell -NoProfile -Command "Add-Type -AssemblyName System.Windows.Forms, System.Drawing
      \$s = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
      \$b = New-Object System.Drawing.Bitmap \$s.Width, \$s.Height
      [System.Drawing.Graphics]::FromImage(\$b).CopyFromScreen(\$s.Location, [System.Drawing.Point]::Empty, \$s.Size)
      \$b.Save((Join-Path (Get-Location) '$1'))"
    ;;
  Linux) import -window root "$1" ;;
  esac || fail "No picture of the screen"
}

starts() { # a name for the logs, and the command
  local name=$1 pid
  shift
  RUST_BACKTRACE=1 RUST_LOG=warn "$@" > "screens/$name.log" 2>&1 &
  pid=$!
  sleep 20
  picture "screens/$name.png"
  cat "screens/$name.log"
  kill -0 $pid 2>/dev/null || fail "$name stopped by itself"
  $python .github/drawn.py "screens/$name.png" || fail "$name isn't on the screen"
  kill $pid
  wait $pid 2>/dev/null
  echo "$name started, and kept running."
}

case $RUNNER_OS in
macOS)
  hdiutil attach -nobrowse -mountpoint /tmp/fullscore dist/desktop/*.dmg || fail "The disk image doesn't open"
  cp -R /tmp/fullscore/Fullscore.app /Applications/
  hdiutil detach /tmp/fullscore
  app=/Applications/Fullscore.app
  codesign --verify --strict --verbose=2 $app || fail "The signature is broken"
  lipo $app/Contents/MacOS/fullscore -verify_arch arm64 x86_64 || fail "It isn't for both processors"
  starts mac $app/Contents/MacOS/fullscore
  ;;
Windows)
  # Two slashes, or this shell takes it for a path.
  dist/desktop/*-setup.exe //S || fail "The installer failed"
  starts windows "$LOCALAPPDATA/Fullscore/fullscore.exe"
  ;;
Linux)
  sudo apt-get install -y ./dist/desktop/*.deb || fail "The package doesn't install"
  starts deb fullscore
  APPIMAGE_EXTRACT_AND_RUN=1 starts appimage dist/desktop/*.AppImage
  ;;
esac
