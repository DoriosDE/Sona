#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
cargo build --locked -p sona-android
cache="${SONA_CACHE:-$PWD/target/android-cache}"
java -cp "$cache/kotlin/*" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler -no-stdlib -no-reflect -cp "$cache/kotlin/kotlin-stdlib-2.1.21.jar" apps/android/src/Bridge.kt apps/android/src/Envelope.kt apps/android/src/CredentialGuard.kt apps/android/src/SpeechMode.kt apps/android/tests/Smoke.kt -d target/smoke.jar
java -Djava.library.path="$PWD/target/debug" -cp "target/smoke.jar:$cache/kotlin/*" de.sona.ime.SmokeKt "$@"
