#!/usr/bin/env bash
# Linux x86_64, Android 35, NDK r27d, JDK 21, Rust 1.100+
set -euo pipefail
cd "$(dirname "$0")/../.."
cache="${SONA_CACHE:-$PWD/target/android-cache}"
out="$PWD/target/apk"
bt="${BUILD_TOOLS:-${ANDROID_HOME:-}/build-tools/35.0.0}"
platform="${ANDROID_JAR:-${ANDROID_HOME:-}/platforms/android-35/android.jar}"
mkdir -p "$cache/kotlin" "$out/assets" "$out/lib"
fetch() {
  test -s "$cache/$1" || curl --fail --location --retry 2 -o "$cache/$1" "$2"
}
maven=https://repo.maven.apache.org/maven2
for path in org/jetbrains/kotlin/kotlin-{compiler,stdlib,script-runtime}/2.1.21 org/jetbrains/kotlin/kotlin-reflect/1.6.10 org/jetbrains/intellij/deps/trove4j/1.0.20200330 org/jetbrains/kotlinx/kotlinx-coroutines-core-jvm/1.8.0 org/jetbrains/annotations/13.0; do
  v=${path##*/}; base=${path%/*}; f=${base##*/}-$v.jar
  fetch "kotlin/$f" "$maven/$path/$f"
done
fetch r8.jar https://dl.google.com/dl/android/maven2/com/android/tools/r8/8.9.35/r8-8.9.35.jar
fetch vosk.aar "$maven/com/alphacephei/vosk-android/0.3.75/vosk-android-0.3.75.aar"
fetch model.zip https://alphacephei.com/vosk/models/vosk-model-small-de-0.15.zip
(cd "$cache" && sha256sum -c -) <apps/android/artifacts.sha256
apps/android/native.sh
for a in arm64-v8a x86_64; do
  mkdir -p "$out/lib/$a"
  t=aarch64; if [[ $a == x86_64 ]]; then t=x86_64; fi
  cp "target/$t-linux-android/release/libsona_android.so" "$out/lib/$a/"
  unzip -p "$cache/vosk.aar" "jni/$a/libvosk.so" > "$out/lib/$a/libvosk.so"
done
stdlib="$cache/kotlin/kotlin-stdlib-2.1.21.jar"
java -cp "$cache/kotlin/*" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler -no-stdlib -no-reflect -jvm-target 1.8 -cp "$platform:$stdlib" apps/android/src/*.kt -d "$out/ime.jar"
java -cp "$cache/r8.jar" com.android.tools.r8.D8 --min-api 28 --lib "$platform" --output "$out" "$out/ime.jar" "$stdlib"
cp "$cache/model.zip" "$out/assets/"
cp apps/android/NOTICE.txt apps/android/LICENSE.txt "$out/assets/"
"$bt/aapt2" compile --dir apps/android/res -o "$out/resources.zip"
"$bt/aapt2" link -I "$platform" --manifest apps/android/AndroidManifest.xml -o "$out/base.apk" "$out/resources.zip"
(cd "$out" && zip -q -0 base.apk classes.dex lib/{arm64-v8a,x86_64}/{libvosk,libsona_android}.so assets/{model.zip,NOTICE.txt,LICENSE.txt})
"$bt/zipalign" -P 16 -f 4 "$out/base.apk" "$out/aligned.apk"
key="$cache/test.p12"
if [[ ! -f $key ]]; then
  keytool -genkeypair -keystore "$key" -storepass android -alias sona-test -keyalg RSA -keysize 3072 -validity 3650 -dname "CN=Sona Local Test"
fi
version=$(sed -n 's/.*android:versionName="\([^"]*\)".*/\1/p' apps/android/AndroidManifest.xml)
apk="$out/Sona-v$version.apk"
"$bt/apksigner" sign --ks "$key" --ks-pass pass:android --out "$apk" "$out/aligned.apk"
"$bt/apksigner" verify --verbose "$apk"
"$bt/zipalign" -c -P 16 4 "$apk"
echo "$apk"
