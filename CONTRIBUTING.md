# Contributing

Shreiber is the desktop app in `desktop/` and the engine it runs on in `src/` (the speech
models, the microphone, model downloads, typing into other apps, and the opt-in Contribute
queue).

- **Build:** see [desktop/README.md](desktop/README.md). The engine needs a C/C++17
  toolchain, CMake and clang (on Linux also `libasound2-dev`); the native Frontier 7B `ggml`
  engine (`cpp/frontier_ggml.cpp`) and `whisper.cpp` (through `whisper-rs`) compile into the
  app.
- **Check the engine:** `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
- **Check the app:** in `desktop/`, `npm run build`, then in `desktop/src-tauri/`,
  `cargo clippy -- -D warnings`. CI runs both on Windows, macOS and Linux.
- **Models** come from the [3Yiddish](https://github.com/TripleU613/3Yiddish) project: the
  Frontier 7B weights are on Hugging Face (`TripleU613/3Yiddish-Frontier-7B`) and the app finds
  the current model through 3Yiddish's `model-latest` release.
- **Releases:** set the same version in `desktop/package.json`, `desktop/src-tauri/Cargo.toml`
  and `Cargo.toml`, then push a `desktop-vX.Y.Z` tag. The *Desktop release* workflow builds
  every installer and makes a draft release with `.github/desktop-release-notes.md` as its text.

By contributing code you agree to license it under [PolyForm Noncommercial 1.0.0](LICENSE),
unless the component specifies a separate license.
