<p align="center">
  <img src="assets/readme/logo.svg" alt="Shreiber" width="420">
</p>

<p align="center">
  <b>Speak Yiddish. Shreiber writes it.</b><br>
  Yiddish speech to text that runs entirely on your own computer.
</p>

<p align="center">
  <a href="#download">Download</a> ·
  <a href="#private-by-design">Privacy</a> ·
  <a href="#type-yiddish-anywhere">Push-to-talk</a> ·
  <a href="BENCHMARK.md">Benchmark</a>
</p>

![Shreiber: talk, and the Yiddish appears](assets/readme/desktop-transcribe-dark.png)

## Why Shreiber

- **On your device, all of it.** The speech model runs on your own computer. Your voice is
  never uploaded, there is no server doing the work, and it keeps working offline.
- **Free. Completely.** No account, no sign-in, no subscription, no tokens, no credits, no
  "free tier". Download it and use it as much as you like.
- **Everywhere you type.** Hold a key in any program (email, WhatsApp, Word, a forum), speak,
  let go, and the Yiddish appears where your cursor is.
- **A proper modern app.** A clean window with light and dark mode, voice notes you can play
  back, drag-and-drop for recordings, and an Update button that keeps it current. Windows,
  Mac and Linux.

> **About speed.** Real speech recognition is heavy work, and Shreiber does all of it on
> your machine instead of on someone else's server. With a graphics card it is quick. On
> an older or weaker computer it takes longer. That is the price of nothing ever leaving
> your computer, and we think it's worth it.

## Download

| Your computer | Download |
| --- | --- |
| **Windows** 10 or 11 | [Shreiber-windows-x64-setup.exe](https://github.com/MeilichM/Shreiber/releases/latest/download/Shreiber-windows-x64-setup.exe) |
| **Mac** with Apple chip (M1 and newer) | [Shreiber-macos-apple-silicon.dmg](https://github.com/MeilichM/Shreiber/releases/latest/download/Shreiber-macos-apple-silicon.dmg) |
| **Linux** (any) | [Shreiber-linux-x64.AppImage](https://github.com/MeilichM/Shreiber/releases/latest/download/Shreiber-linux-x64.AppImage) |
| **Linux** (Ubuntu, Debian, Mint) | [Shreiber-linux-x64.deb](https://github.com/MeilichM/Shreiber/releases/latest/download/Shreiber-linux-x64.deb) |

Older versions and checksums are on the [releases page](https://github.com/MeilichM/Shreiber/releases).

The first time you open it, Shreiber offers to download its speech model, **Frontier 7B**
(about 5.9 GB, once). After that, everything happens on your computer.

**Had 3Yiddish Desktop?** Shreiber is the same app under its new name. Update as usual: your
model, recordings and settings carry over, and Shreiber replaces the old app.

<details>
<summary><b>Windows</b> says "Windows protected your PC"</summary>

Shreiber isn't signed with a paid certificate, so Windows doesn't recognize it yet. Click
**More info**, then **Run anyway**.
</details>

<details>
<summary><b>Mac</b> says it "can't be opened" or "Apple could not verify" it</summary>

Same reason: no paid Apple certificate. Open the `.dmg`, drag **Shreiber** into
**Applications**, and open it once. When the Mac refuses, go to **System Settings → Privacy &
Security**, scroll down, and click **Open Anyway** next to Shreiber. You only do this once.

If it says the app "is damaged", it isn't. Open **Terminal** and paste:

```sh
xattr -dr com.apple.quarantine /Applications/Shreiber.app
```

**Push-to-talk keeps opening System Settings?** Coming from 3Yiddish Desktop 0.7.2 or older,
macOS may still hold permissions for the old app. Quit Shreiber, paste this into
**Terminal**, then open Shreiber and allow the microphone and Accessibility again (once):

```sh
tccutil reset Accessibility com.threeyiddish.desktop; tccutil reset Microphone com.threeyiddish.desktop
```
</details>

<details>
<summary><b>Linux</b>: AppImage or .deb?</summary>

- **AppImage** works on most distributions: `chmod +x Shreiber-linux-x64.AppImage && ./Shreiber-linux-x64.AppImage`
- **.deb** for Ubuntu, Debian, Mint and friends: `sudo apt install ./Shreiber-linux-x64.deb`,
  then find Shreiber in your apps menu.
</details>

## Use it

Click the mic, or hold **Space**, and talk. Let go, and the Yiddish appears. Your recording
stays above it as a voice note, so you can play yourself back. Click the text to copy it.

Already have a recording? Click **+**, drag the file in, or paste it with Ctrl+V. Voice
messages from phone keyboards (Opus/WebM) work too.

<p align="center"><img src="assets/readme/desktop-transcribe-light.png" alt="The same screen in light mode" width="640"></p>

**Graphics card or processor.** Shreiber uses your graphics card when it can (about ten
times faster) and the processor otherwise. Macs always use their Apple chip's graphics. The
**CPU/GPU** button at the top shows which one is working, and switches between them.

**Models.** Frontier 7B is the newest and most accurate (see the [benchmark](BENCHMARK.md)).
If you used an older version, its Whisper- or Omnilingual-based model is still on your
computer: pick it from the **Model** button, or use **Transcribe again with…** on a recording.

## Type Yiddish anywhere

Hold **F9** in any program, speak, and let go: the Yiddish is typed right where your cursor
is. A small pill at the bottom of the screen shows while it listens.

- Pick another key or combination in **Settings** (the gear), or turn push-to-talk off.
- While it's on, closing the window keeps Shreiber in the tray (the menu bar on a Mac), so
  the key keeps working.
- **Start with Windows** / **Open at login** starts it quietly when you sign in.
- On a Mac, the first press asks for the microphone and for permission to type into other
  apps. Say yes to both.

![Settings: push-to-talk, models, history](assets/readme/desktop-settings-dark.png)

<details>
<summary><b>Linux</b>: push-to-talk</summary>

- **X11** works the same as Windows.
- **Wayland** (KDE, GNOME 48 and newer, Hyprland): the key goes through your desktop's
  shortcut settings. KDE and GNOME ask you to confirm it the first time. **Hyprland** takes
  it from its config, e.g. in `~/.config/hypr/hyprland.conf`:

  ```
  bind = , F9, global, com.threeyiddish.desktop:push-to-talk
  ```

  or with a Lua config (Omarchy), in `~/.config/hypr/bindings.lua`:

  ```lua
  local shreiber = hl.dsp.global("com.threeyiddish.desktop:push-to-talk")
  o.bind_hold("F9", "Shreiber: start talking", function() hl.dispatch(shreiber) end,
    "Shreiber: stop talking", function() hl.dispatch(shreiber) end)
  ```

- On Wayland the words are typed with `wtype`; install it if your system hasn't.
- The pill floats with `gtk-layer-shell` (inside the AppImage; on Ubuntu it comes with the
  .deb; on Arch, `pacman -S gtk-layer-shell`). Without it, push-to-talk works without the pill.
</details>

## Private by design

Your recordings and their text stay on your computer. Shreiber only goes online for three
things:

| When | What | What is sent |
| --- | --- | --- |
| First run, or when you pick a model | Downloads the speech model | Nothing about you: it's a file download |
| Now and then | Checks for a new version of Shreiber or the model | Nothing about you |
| **Only if you turn on Contribute** | Sends what you choose to send | See below |

**Contribute is off unless you turn it on.** Shreiber's speech models come from the
[3Yiddish](https://github.com/TripleU613/3Yiddish) project, and real voices with real
corrections are how they get better. If you want to help, Contribute lets you record a few
sentences, fix the words the model got wrong, and send them to the 3Yiddish project. Turned
on, it also sends what you transcribe *from then on* (recordings, their text, and technical
facts like versions, GPU or CPU, and timings), never anything from before. No name is
required and no computer ID is sent. Turn it off in Settings at any time.

**History** in Settings shows how many recordings Shreiber keeps, and **Clear** deletes them.

<p align="center"><img src="assets/readme/desktop-contribute-light.png" alt="Contribute: say it, fix what it heard, send" width="640"></p>

## How good is it?

On a test of free, natural heimish speech, Frontier 7B gets about **8.3 words in 100
wrong**. That makes it the most accurate free option we tested, and the best one that runs
on your own computer. Paid online services still do better. All 22 tools and models we
compared are in the [benchmark](BENCHMARK.md).

## Built on 3Yiddish

Shreiber stands on the work of **[TripleU613](https://github.com/TripleU613)** and his
[3Yiddish](https://github.com/TripleU613/3Yiddish) project. The speech models, the engine
that runs them and almost everything that makes Shreiber understand Yiddish come from there.
Shreiber started as a desktop app for 3Yiddish and is now its own app, focused on one thing:
a private, free, on-device desktop experience. The 3Yiddish project goes its own way, with
a terminal app and more.

The full list of what Shreiber is built on, with each part's license, is in [NOTICE](NOTICE).

## Build it yourself

You need Rust, Node.js 20+, CMake and a C++ compiler. Then:

```sh
cd desktop
npm install
npm run tauri build
```

The details for each system are in [desktop/README.md](desktop/README.md), and
[CONTRIBUTING.md](CONTRIBUTING.md) covers checks and releases.

## License

[PolyForm Noncommercial 1.0.0](LICENSE): use it, share it, change it. **Don't sell it.**
The speech models and other separately licensed parts keep their own terms (see [NOTICE](NOTICE)).
