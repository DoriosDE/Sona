FROM rust:1.100.1-bookworm AS desktop
RUN rustup component add clippy rustfmt
WORKDIR /sona

FROM eclipse-temurin:21-jdk-jammy AS jdk
FROM desktop AS android
COPY --from=jdk /opt/java/openjdk /opt/java/openjdk
ENV JAVA_HOME=/opt/java/openjdk ANDROID_HOME=/opt/android
ENV PATH="$JAVA_HOME/bin:$PATH" ANDROID_NDK_HOME=/opt/android/ndk/27.3.13750724
RUN apt-get update && apt-get install -y --no-install-recommends zip unzip \
    && rm -rf /var/lib/apt/lists/* \
    && rustup target add aarch64-linux-android x86_64-linux-android
RUN curl -fsSL --retry 3 https://dl.google.com/android/repository/commandlinetools-linux-11076708_latest.zip -o /tmp/tools.zip \
    && mkdir -p "$ANDROID_HOME/cmdline-tools" "$ANDROID_HOME/licenses" \
    && unzip -q /tmp/tools.zip -d /tmp \
    && mv /tmp/cmdline-tools "$ANDROID_HOME/cmdline-tools/latest" \
    && rm /tmp/tools.zip
RUN --mount=type=secret,id=android-license,target=/opt/android/licenses/android-sdk-license,required=true \
    set -e; for attempt in 1 2 3; do \
      "$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" "platforms;android-35" "build-tools;35.0.0" "ndk;27.3.13750724" && break; \
      sleep 5; \
    done; \
    test -f "$ANDROID_HOME/platforms/android-35/android.jar"; \
    test -x "$ANDROID_HOME/build-tools/35.0.0/aapt2"; \
    test -x "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/clang"
