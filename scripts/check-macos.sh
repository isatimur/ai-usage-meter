#!/bin/sh
set -e
cd "$(dirname "$0")/.."

APP_BINARY="target/xcode/Build/Products/Release/AIUsageMeter.app/Contents/MacOS/AIUsageMeter"

step() {
  echo "==> $1 ($(date +%H:%M:%S))"
}

swift_tests() {
  (cd app && xcodebuild -project AIUsageMeter.xcodeproj -scheme AIUsageMeter -derivedDataPath ../target/xcode \
    -destination "platform=macOS,arch=$1" CODE_SIGN_IDENTITY="-" test)
}

step "Lint"
cargo clippy --workspace --all-targets --locked -- -D warnings
step "Rust tests"
cargo test --workspace --locked
step "Build the app and pack the DMG (ad-hoc signed)"
rm -rf dist
env -u AIUM_SIGN_IDENTITY -u AIUM_NOTARY_PROFILE scripts/package.sh
step "Swift tests, Apple silicon"
swift_tests arm64
step "Swift tests, Intel under Rosetta"
swift_tests x86_64
step "DMG and universal binary"
hdiutil verify dist/AIUsageMeter-*.dmg
lipo "$APP_BINARY" -verify_arch arm64 x86_64
step "All macOS checks passed"
