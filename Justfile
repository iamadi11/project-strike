# Project Strike task runner. quality/gates.yaml calls these recipes; keep names stable.
# Exit code 78 = "not executed" (tool/SDK missing or suite not implemented) — counts as FAIL in gates.

set shell := ["bash", "-euo", "pipefail", "-c"]

apps := "--exclude strike-server --exclude strike-desktop --exclude strike-mobile"

default:
    @just --list

# --- fast loop ---------------------------------------------------------------

check:
    cargo check --workspace --all-targets

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

clippy:
    cargo clippy --workspace --all-targets -- -D warnings

lint: fmt-check clippy

# Unit + property tests: library/bin unit tests of every crate except the app shells.
test-unit:
    cargo nextest run --workspace {{apps}} --lib --bins --profile ci
    cargo nextest list --workspace {{apps}} --lib --bins --message-format json | python3 tools/ci/check_test_count.py --metric unit_test_count

# Headless Bevy integration tests (tests/ directories). Fails if none exist — G2.integration activates at M2.
test-integration:
    cargo nextest run --workspace {{apps}} --tests --profile ci --no-tests=fail -E 'kind(test)'
    cargo nextest list --workspace {{apps}} --tests -E 'kind(test)' --message-format json | python3 tools/ci/check_test_count.py --metric integration_test_count

# Governance tooling tests (Python stdlib).
test-ci:
    python3 -m unittest discover -s tools/ci/tests -t tools/ci/tests

test: test-unit test-ci

deny:
    cargo deny check

coverage:
    @command -v cargo-llvm-cov >/dev/null || { echo "NOT EXECUTED: cargo-llvm-cov missing (cargo install cargo-llvm-cov)" >&2; exit 78; }
    cargo llvm-cov nextest -p strike-sim --summary-only

verify tier="pr":
    python3 tools/ci/run_gates.py --tier {{tier}}

# --- StrikeTestLab -------------------------------------------------------------

# ponytail: every suite is a stub until StrikeTestLab exists (M1-5); exits 78 so active gates fail honestly.
lab suite:
    @echo "NOT EXECUTED: StrikeTestLab suite '{{suite}}' not implemented yet (BACKLOG M1-5)" >&2; exit 78

# --- builds ------------------------------------------------------------------

build-server:
    cargo build -p strike-server --release
    target/release/strike-server --smoke

build-desktop:
    cargo build -p strike-desktop --release

# Android: cargo-ndk builds libstrike_mobile.so, Gradle packages a debug APK and a (unsigned) release AAB.
build-android:
    #!/usr/bin/env bash
    set -euo pipefail
    missing=()
    command -v cargo-ndk >/dev/null || missing+=("cargo-ndk (cargo install cargo-ndk)")
    [[ -n "${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}" ]] || missing+=("ANDROID_NDK_HOME")
    [[ -n "${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}" ]] || missing+=("ANDROID_HOME (Android SDK)")
    command -v java >/dev/null || missing+=("java 17+")
    if (( ${#missing[@]} )); then
      echo "NOT EXECUTED: Android toolchain missing: ${missing[*]} (see SETUP.md §1)" >&2; exit 78
    fi
    cd apps/mobile/android
    cargo ndk -t arm64-v8a --platform 31 -o app/src/main/jniLibs build -p strike-mobile --release --lib
    ./gradlew --no-daemon assembleDebug bundleRelease
    ls -la app/build/outputs/apk/debug/*.apk app/build/outputs/bundle/release/*.aab

# iOS: simulator build of the Xcode scaffold (device archive + signing arrive with M1-6 / M7).
build-ios:
    #!/usr/bin/env bash
    set -euo pipefail
    command -v xcodebuild >/dev/null || { echo "NOT EXECUTED: xcodebuild missing (macOS + Xcode required)" >&2; exit 78; }
    rustup target list --installed | grep -q aarch64-apple-ios-sim || { echo "NOT EXECUTED: rust target aarch64-apple-ios-sim missing" >&2; exit 78; }
    xcodebuild -project apps/mobile/ios/StrikeMobile.xcodeproj -scheme StrikeMobile -configuration Debug \
      -sdk iphonesimulator -arch arm64 -derivedDataPath target/xcode build CODE_SIGNING_ALLOWED=NO

# --- assets (pipeline lands in BACKLOG M2-8) -------------------------------------

export-assets:
    @echo "NOT EXECUTED: asset export pipeline (art-src/export.py via Blender CLI) lands in BACKLOG M2-8" >&2; exit 78

validate-assets:
    @echo "NOT EXECUTED: asset validation (ADR-0008 budgets) lands in BACKLOG M2-8" >&2; exit 78
