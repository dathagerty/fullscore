#!/bin/bash
# Builds the desktop app and packs it for people to download, into dist/desktop/.
# Usage: tools/package.sh, on the system it is for. Needs cargo-packager 0.11.8, and on a Mac the
# Rust targets aarch64-apple-darwin and x86_64-apple-darwin.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=$PWD/dist/desktop
rm -rf "$out"
mkdir -p "$out"

pack() { # formats, then other options for cargo-packager
  cargo packager --release -p fullscore --out-dir "$out/packed" --formats "$@"
}

keep() { # what it made, and the system to name it after
  mv "$out"/packed/$1 "$out/Fullscore-$version-$2"
}

case $(uname -s) in
Darwin)
  export MACOSX_DEPLOYMENT_TARGET=11.0
  both=target/universal-apple-darwin/release
  cargo build --locked --release -p fullscore --target aarch64-apple-darwin --target x86_64-apple-darwin
  mkdir -p $both
  lipo -create -output $both/fullscore target/{aarch64,x86_64}-apple-darwin/release/fullscore
  pack dmg --binaries-dir "$PWD/$both" --target universal-apple-darwin
  keep '*.dmg' mac.dmg
  ;;
MINGW* | MSYS*)
  # Without this it needs a Visual C++ runtime that not every computer has.
  export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static"
  target=x86_64-pc-windows-msvc
  cargo build --locked --release -p fullscore --target $target
  pack nsis --binaries-dir "$PWD/target/$target/release" --target $target
  keep '*-setup.exe' windows-setup.exe
  ;;
Linux)
  cargo build --locked --release -p fullscore
  # cargo-packager fetches this for itself, but so that only whoever made the AppImage could run it.
  run=${XDG_CACHE_HOME:-$HOME/.cache}/.cargo-packager/AppImage/AppRun-x86_64
  mkdir -p "$(dirname "$run")"
  curl -sSfL -o "$run" https://github.com/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-x86_64
  echo "f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f  $run" | sha256sum --check --quiet
  chmod 755 "$run"
  pack deb,appimage --binaries-dir "$PWD/target/release"
  keep '*.deb' linux.deb
  keep '*.AppImage' linux.AppImage
  ;;
esac
rm -rf "$out/packed"
ls -l "$out"
