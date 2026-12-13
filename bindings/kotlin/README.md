# Android / Kotlin bindings

The Android build uses the same UniFFI crate as Swift and targets Android API 29 for `arm64-v8a` and `x86_64`. The published Android zip is `syntax-workout-android.zip` on the GitHub Release described in `bindings/RELEASE-ARTIFACTS.md`.

## Build

Install the Android NDK and `cargo-ndk`, then run from the repository root.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
bindings/kotlin/check.sh
```

Set `ANDROID_NDK_HOME` to your NDK directory. On macOS, the script can find the latest installed version under `~/Library/Android/sdk/ndk/`. The check builds the artifacts in `bindings/kotlin/dist/`, verifies the libraries and Kotlin declarations, and validates `artifact.sha256` from that directory.

## Use in an Android module

Copy the contents of `dist/jniLibs/` to `src/main/jniLibs/` and the contents of `dist/kotlin/` to `src/main/kotlin/` in your module. Preserve the ABI and Kotlin package directories. Copy both sets of files from the same build. [Android Developers](https://developer.android.com/studio/projects/gradle-external-native-builds)

Add the JNA Android AAR from Maven Central and configure the module for the supported API level and ABIs in `build.gradle.kts`. [JNA Android setup](https://github.com/java-native-access/jna/blob/5.15.0/www/FrequentlyAskedQuestions.md)

```kotlin
android {
    defaultConfig {
        minSdk = 29
        ndk { abiFilters += listOf("arm64-v8a", "x86_64") }
    }
}

dependencies {
    implementation("net.java.dev.jna:jna:5.15.0@aar")
}
```

Use a 4 KB page-size system image for `x86_64` testing with this JNA AAR. Its `x86_64` `libjnidispatch.so` has 4 KB ELF alignment. [Android page-size requirements](https://developer.android.com/guide/practices/page-sizes)

Import `com.yuanjiasu.syntax.sdk.parseDocument` to read workout Markdown or `com.yuanjiasu.syntax.sdk.applyCommand` to apply a `WorkoutCommand`.
Read `errorMessage` on `BoundaryException.Validation` or `BoundaryException.InternalFailure` for the original Rust message.
