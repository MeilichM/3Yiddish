#!/usr/bin/env bash
# NativeActivity packaging. No Gradle or Kotlin.
set -euo pipefail
cd "$(dirname "$0")/.."
export ANDROID_HOME="${ANDROID_HOME:-$HOME/Android/Sdk}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/30.0.16248370}"
export ANDROID_JAR="$ANDROID_HOME/platforms/android-35/android.jar"
export PATH="$ANDROID_HOME/build-tools/35.0.0:$HOME/.cargo/bin:$PATH"
profile=debug
cargo_args=()
link_args=(--debug-mode)
if [[ ${1:-} == --release ]]; then
    tag=${2:?Pass an app-vMAJOR.MINOR.PATCH tag}
    python3 android/version.py "$tag" >/dev/null
    shift 2
    if (( $# )); then echo "Release APKs require both architectures" >&2; exit 2; fi
    profile=release
    cargo_args=(--release)
    link_args=()
    export CARGO_PROFILE_RELEASE_STRIP=symbols
fi
out="$PWD/android/build"
mkdir -p "$out"
# The debug keystore, native toolchains and published APK are shared by builds.
# Keep the lock on the shell's open file description until cleanup completes.
exec 9>"$out/build.lock"
python3 -c 'import fcntl; fcntl.flock(9, fcntl.LOCK_EX)'
work=$(mktemp -d "$out/work.XXXXXXXX")
trap 'python3 -c "import shutil,sys; shutil.rmtree(sys.argv[1])" "$work"' EXIT
mkdir -p "$work/classes"
if [ "$#" = 0 ]; then set -- arm64-v8a x86_64; fi
for abi do
    case "$abi" in
        arm64-v8a) triple=aarch64-linux-android ;;
        x86_64) triple=x86_64-linux-android ;;
        *) echo "Unsupported ABI $abi" >&2; exit 1 ;;
    esac
    cargo ndk --platform 28 -t "$abi" -o "$work/lib" build --locked "${cargo_args[@]}" --lib
    # Build the same CLI as a separate process so its model work cannot block Slint.
    (
        export CARGO_TARGET_DIR="$PWD/target/companion"
        export CMAKE_TOOLCHAIN_FILE="$out/toolchain-$abi.cmake"
        printf 'set(ANDROID_ABI %s)\nset(ANDROID_PLATFORM android-28)\ninclude("%s/build/cmake/android.toolchain.cmake")\n' "$abi" "$ANDROID_NDK_HOME" >"$CMAKE_TOOLCHAIN_FILE"
        export WHISPER_DONT_GENERATE_BINDINGS=1 GGML_OPENMP=OFF GGML_NATIVE=OFF
        cd ..
        cargo ndk --platform 28 -t "$abi" build --locked "${cargo_args[@]}" --bin 3yiddish
        cp "$CARGO_TARGET_DIR/$triple/$profile/3yiddish" "$work/lib/$abi/lib3yiddish_cli.so"
        runtime=$(find "$ANDROID_NDK_HOME/toolchains/llvm/prebuilt" -path "*/sysroot/usr/lib/$triple/libc++_shared.so" -print -quit)
        cp "$runtime" "$work/lib/$abi/libc++_shared.so"
    )
done
python3 android/slint_ime.py "$triple" "$work/SlintAndroidJavaHelper.java"
javac --release 11 -classpath "$ANDROID_JAR" -d "$work/classes" android/MainActivity.java "$work/SlintAndroidJavaHelper.java"
d8 --min-api 28 --lib "$ANDROID_JAR" --output "$work" "$work/classes/org/tripleu/yiddish/MainActivity.class" "$work/classes/dev/slint/android/"*.class
aapt2 compile --dir android/res -o "$work/res.zip"
aapt2 link "${link_args[@]}" -I "$ANDROID_JAR" --manifest android/AndroidManifest.xml -o "$work/app.apk" "$work/res.zip"
cd "$work"
zip -q app.apk classes.dex lib/*/*.so
zipalign -P 16 4 app.apk aligned.apk
if [[ $profile == release ]]; then
    zipalign -c -P 16 4 aligned.apk
    mkdir -p "$out/$tag"
    mv aligned.apk "$out/$tag/unsigned.apk"
    echo "$out/$tag/unsigned.apk"
    exit 0
fi
# Public debug key password, generated only for this ignored build directory.
if [ ! -f "$out/debug.jks" ]; then
    keytool -genkeypair -keystore "$out/debug.jks" -alias debug -keyalg RSA -validity 3650 -dname CN=Debug -storepass android -keypass android
fi
apksigner sign --ks "$out/debug.jks" --ks-pass pass:android --out 3Yiddish-debug.apk aligned.apk
apksigner verify 3Yiddish-debug.apk
mv -f 3Yiddish-debug.apk.idsig "$out/"
mv -f 3Yiddish-debug.apk "$out/"
echo "$out/3Yiddish-debug.apk"
