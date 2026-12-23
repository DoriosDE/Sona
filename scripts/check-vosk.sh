#!/usr/bin/env bash
# Compare CLI and JNI with the same trusted library, model and non-sensitive fixture.
set -euo pipefail
cd "$(dirname "$0")/.."
model=${1:?Usage: check-vosk.sh MODEL_DIR, the absolute path of the unpacked German model}
: "${SONA_VOSK_LIBRARY:?Set SONA_VOSK_LIBRARY to an absolute path}"
: "${SONA_TEST_PCM:?Set SONA_TEST_PCM to a speech recording in mono s16le at 16 kHz}"
SONA_TEST_MODEL="$model" cargo test --locked -p sona-vosk --test offline -- --ignored
cli=$(cargo run --locked --quiet -p sona-cli -- vosk de --model "$model" < "$SONA_TEST_PCM")
jni=$(bash apps/android/smoke.sh "$model" "$SONA_TEST_PCM" | sed -n 's/^Offline preview=true, text=//p')
if [[ -z "$cli" || "$cli" != "$jni" ]]; then
    echo "Missing preview or different final results" >&2
    exit 1
fi
echo "Vosk: CLI and JNI agree"
