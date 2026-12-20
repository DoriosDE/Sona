#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked -p sona-ime
cache="${SONA_CACHE:-$PWD/target/android-cache}"
java -cp "$cache/kotlin/*" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler -no-stdlib -no-reflect -cp "$cache/kotlin/kotlin-stdlib-2.1.21.jar" android/src/Bridge.kt android/src/Envelope.kt android/src/Output.kt android/tests/Smoke.kt -d target/smoke.jar
java -Djava.library.path="$PWD/target/debug" -cp "target/smoke.jar:$cache/kotlin/*" de.sona.ime.SmokeKt "$@"
