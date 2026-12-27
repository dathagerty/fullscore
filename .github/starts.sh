#!/bin/bash
# Installs what tools/package.sh made, starts it as installed, and fails unless it is still running
# and on the screen after a while, and opens the files it is given. Leaves pictures of the screen and what it printed in screens/.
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

# A score that is opened is soon on the shelf, so that is where to look.
kept() { # the shelf, a title, and what should have opened it
  for _ in $(seq 60); do
    [ -s "$1/$2.fullscore" ] && echo "$3 opened $2." && return
    sleep 1
  done
  ls -l "$1"
  picture "screens/$2.png"
  fail "$3 didn't open the file"
}

# The first is to be opened with Fullscore, the second by whatever is there for its kind.
opens() { # the shelf, a command for the first, and one for the second
  local shelf=$1 files
  files=$(mktemp -d)
  cat > "$files/one.musicxml" <<XML
<score-partwise version="4.0"><work><work-title>Handed over</work-title></work>
<part-list><score-part id="P1"><part-name>Oboe</part-name></score-part></part-list>
<part id="P1"><measure number="1"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time></attributes>
<note><pitch><step>A</step><octave>4</octave></pitch><duration>4</duration><type>whole</type></note></measure></part></score-partwise>
XML
  $2 "$files/one.musicxml" &
  kept "$shelf" "Handed over" "$2"
  sed 's/Handed over/By itself/' "$shelf/Handed over.fullscore" > "$files/two.fullscore"
  $3 "$files/two.fullscore" &
  kept "$shelf" "By itself" "$3"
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
  opens "$HOME/Library/Application Support/fullscore/scores" "open -a $app" open
  osascript -e 'quit app "Fullscore"'
  ;;
Windows)
  # Two slashes, or this shell takes it for a path.
  dist/desktop/*-setup.exe //S || fail "The installer failed"
  starts windows "$LOCALAPPDATA/Fullscore/fullscore.exe"
  double_click() { powershell -NoProfile -Command "Invoke-Item '$(cygpath -w "$1")'"; }
  opens "$(cygpath "$APPDATA")/fullscore/data/scores" "$(cygpath "$LOCALAPPDATA")/Fullscore/fullscore.exe" double_click
  taskkill //F //IM fullscore.exe
  ;;
Linux)
  sudo apt-get install -y libglib2.0-bin shared-mime-info desktop-file-utils
  sudo apt-get install -y ./dist/desktop/*.deb || fail "The package doesn't install"
  starts deb fullscore
  opens "${XDG_DATA_HOME:-$HOME/.local/share}/fullscore/scores" fullscore "gio open"
  pkill -x fullscore
  APPIMAGE_EXTRACT_AND_RUN=1 starts appimage dist/desktop/*.AppImage
  ;;
esac
