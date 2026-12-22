#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
ndk="${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME}/toolchains/llvm/prebuilt/linux-x86_64/bin"
for target in aarch64-linux-android x86_64-linux-android; do
  cargo_target=${target//-/_}
  export "CC_${cargo_target}=$ndk/${target}28-clang" "AR_${cargo_target}=$ndk/llvm-ar"
  export "CARGO_TARGET_${cargo_target^^}_LINKER=$ndk/${target}28-clang"
  export "CARGO_TARGET_${cargo_target^^}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384 -C strip=symbols"
  cargo build --locked -p sona-android --release --target "$target"
done
