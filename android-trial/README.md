# SmartNote speed trial for Android

A one-screen app that answers one question: is SmolLM2 fast enough on a phone? It downloads the model once, corrects a note with SmartNote's own engine, and shows how long that took. It is not the SmartNote Android app, and it is not for Google Play.

It is kept apart from the desktop app: it has its own Rust workspace, and uses one fixed version of `engine/`.

- `native/` joins the engine to Android (Rust).
- `app/` is the screen and the download (Java, no libraries).

It needs Android 9 or newer and a 64-bit ARM processor with the dot product instructions, which most phones have had since about 2019.

## Build it

You need the Android SDK, NDK 28.2, Rust with the `aarch64-linux-android` target, `cargo-ndk`, and Gradle 8.14.

```
(cd native && cargo ndk -t arm64-v8a -P 28 -o ../app/src/main/jniLibs build --release --locked --lib)
gradle assembleRelease
```

The app is signed with your computer's test key. A copy built on another computer only installs after the first one is removed.
