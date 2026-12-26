#!/bin/bash
# Xcode runs this to build the program, and then puts the rest of the app around it and signs it.
set -euo pipefail
cd "$SRCROOT/.."
case $PLATFORM_NAME in
iphonesimulator) target=aarch64-apple-ios-sim ;;
*) target=aarch64-apple-ios ;;
esac
# Without Xcode's settings for the device: cargo also builds programs that run on this Mac.
env -i HOME="$HOME" PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/opt/homebrew/opt/rustup/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin:$PATH" \
  ${DEVELOPER_DIR:+DEVELOPER_DIR="$DEVELOPER_DIR"} ${CARGO_HOME:+CARGO_HOME="$CARGO_HOME"} ${RUSTUP_HOME:+RUSTUP_HOME="$RUSTUP_HOME"} \
  IPHONEOS_DEPLOYMENT_TARGET="$IPHONEOS_DEPLOYMENT_TARGET" CARGO_PROFILE_RELEASE_STRIP=symbols \
  cargo build --locked --release -p fullscore --target $target
mkdir -p "$(dirname "$TARGET_BUILD_DIR/$EXECUTABLE_PATH")"
cp "target/$target/release/fullscore" "$TARGET_BUILD_DIR/$EXECUTABLE_PATH"
