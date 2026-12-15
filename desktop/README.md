# Shreiber: the desktop app

Click the mic (or hold **Space**), speak, and the Yiddish appears. Click it to copy. Drop or
paste a recording to transcribe it. Everything runs on the computer; nothing is sent anywhere
unless the person switches on Contribute.

**Push-to-talk:** hold **F9** in any program, speak, let go, and the Yiddish is typed where
the cursor is. Another key or combination (Ctrl+Shift+Y, Caps Lock, a macro key...) can be
picked in **Settings** (the gear), or push-to-talk switched off there. While it is on, closing
the window keeps Shreiber in the tray so the shortcut keeps working; **Start with Windows** in
Settings starts it there at sign-in.

**Contribute** (opt-in, top of the window): say something in your own words, read what the
model wrote, click the words it got wrong and fix them, and press **Send** when you have a
few; the takes go to the 3Yiddish project. It explains what contributing means first and keeps
the takes in `state/contributions/`.

It is a [Tauri](https://tauri.app) app: the speech engine is the Rust library in this
repository's root (`../src`), called directly in the same process. The window is React with
[shadcn/ui](https://ui.shadcn.com) components; JavaScript is only used to build it, nothing
extra is installed on the computer it runs on.

Data lives in the per-user folder `3yiddish` (the name from before the rename, kept so
downloaded models are found): `%APPDATA%\3yiddish`, `~/Library/Application Support/3yiddish`
or `~/.local/share/3yiddish`. The app's recordings and settings are in `state/desktop/` there.
The app identifier stays `com.threeyiddish.desktop` for the same reason: macOS ties its
permissions to it, and the updater and settings paths depend on it.

## Build it

You need Rust, Node.js 20+, and what whisper.cpp needs to compile: a C++ compiler, CMake
3.21+ and libclang. On Linux also the [Tauri system packages](https://tauri.app/start/prerequisites/).

```sh
cd desktop
npm install
npm run tauri dev                         # run it while developing
npm run tauri build                       # installers (Windows: setup .exe)
npm run tauri build -- --no-bundle        # just the program
npm run tauri build -- --features vulkan  # graphics card build (Windows, Linux)
```

The graphics-card build needs the [Vulkan SDK](https://vulkan.lunarg.com/) to compile, and
only the graphics driver to run. Macs always use the Apple GPU.

### Windows

Run every build command through `scripts\win-env.ps1`:

```powershell
powershell -ExecutionPolicy Bypass -File scripts\win-env.ps1 npx tauri build --features vulkan
```

It finds a Visual Studio with the C++ libraries, CMake, Ninja, libclang and the Vulkan SDK,
and builds into `%USERPROFILE%\.3yb` (the program and the installers end up in
`%USERPROFILE%\.3yb\release`). The short folder matters: the GPU build nests files so deep
that the compiler cannot open them under a long path like Documents\GitHub\....

Missing pieces, all per-user (no admin):

```powershell
pip install --target $env:USERPROFILE\.libclang libclang
pip install --target $env:USERPROFILE\.cmake cmake
pip install --target $env:USERPROFILE\.ninja ninja
```

## Layout

- `src-tauri/src/lib.rs`: the Rust commands the window calls (microphone, transcribe, model
  download, GPU/CPU, tray, start at sign-in).
- `src-tauri/src/ptt.rs`: push-to-talk (the global shortcut, record, transcribe, type).
- `src-tauri/src/contribute.rs`: Contribute and sharing, on the engine's `freebench` and
  `share`.
- `src-tauri/windows/hooks.nsh`: the Windows installer's step that replaces an installed
  3Yiddish Desktop (the app's name up to 0.7.2).
- `src/App.tsx`: the main screen. `src/components/`: voice notes, the composer, first-run
  setup, settings.
- `src/components/ui/`: shadcn components (copied in, edit freely).
- `app-icon.svg`: the icon; `npx tauri icon app-icon.svg` regenerates `src-tauri/icons/`.
