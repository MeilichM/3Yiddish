Shreiber: speak Yiddish, get Yiddish text, entirely on your own computer. Free, with no account,
no tokens and no credits. Built on [3Yiddish](https://github.com/TripleU613/3Yiddish) by TripleU613.

**Which file?**

| Computer | File |
| --- | --- |
| Windows | `Shreiber-windows-x64-setup.exe` |
| Mac, Apple chip (M1 and newer) | `Shreiber-macos-apple-silicon.dmg` |
| Linux | `Shreiber-linux-x64.AppImage`, or the `.deb` for Ubuntu/Debian/Mint |

Already have the app? It shows an **Update** button when a new version is out. The
`.app.tar.gz` and `latest.json` files are for that button; there is no need to download them.

The apps are not signed with a paid certificate, so Windows and macOS warn the first time.
The [README](https://github.com/MeilichM/Shreiber#download) shows how to get past that.

**What's in it:** transcribe by talking (click the mic or hold Space) or by dropping in a
recording; TripleU's speech models (Frontier 7B, v3 and v4, Whisper, Omnilingual); push-to-talk that types Yiddish into any
program (F9 by default); opt-in Contribute; light and dark mode.

**New in 0.9.8: TripleU's newest speech models.** Shreiber's version now matches the
3Yiddish engine it is built on.
- **Frontier v4** and **Frontier v3** in the model menu. v3 is the best at loshn koydesh. Each is
  an 8.6 GB download and slower than Frontier 7B, so a graphics card helps. Frontier 7B stays the
  main model; nothing new is downloaded unless you pick it.
- The menu says what each model is good at ("fast", "slow"), and lists every model even
  without a connection.
- Long recordings on Frontier show the words as they come, not only at the end.
- A recording file that was cut short is transcribed up to where it stops, instead of failing.

**0.8.0: 3Yiddish Desktop is now Shreiber.** Same app, new name, its own project.
- Updating replaces 3Yiddish Desktop with Shreiber. Your model, recordings and settings carry
  over, and so does starting at sign-in.
- Push-to-talk pastes again in apps set to the Yiddish/Hebrew keyboard on Windows (the words
  went missing there).
- Mac: the app now keeps its permissions across updates. Updating from 0.7.2 or older, macOS
  may ask once more for the microphone and Accessibility; if push-to-talk keeps opening System
  Settings, see the [README](https://github.com/MeilichM/Shreiber#download) (Mac section).
- New icon and logo.

**0.7.2:** fixes for 0.7.1.
- Transcribing works again: 0.7.1 answered "Could not hear anything" to every recording.
- The Whisper- and Omnilingual-based models you already have are back in the model menu.

**0.7.1:**
- **Frontier 7B**, TripleU's new speech model: about 8.3 wrong words per 100. It is a 5.9 GB
  download, offered by the app; a graphics card makes it much faster. The Whisper- and
  Omnilingual-based models you already have stay, and can still be picked from the model menu.
- Recordings from phone keyboards (Opus/WebM) can be transcribed.

**0.6.4:** Chat is gone. The app is about transcribing Yiddish, and nothing else is
downloaded or running in the background for it. If you downloaded chat before, its files (about
6.4 GB) can be deleted: the `state\chat` folder in the app's data folder.

**0.6.3:**
- **Battery fix.** A recording left running (or a push-to-talk key that never let go) now stops
  by itself after 2 minutes, so the microphone no longer stays on and the computer can sleep.
- **Update button.** The app shows an **Update** button when a newer version is out; one click
  downloads it, installs it and reopens the app.

**0.6.2 (Linux):** the AppImage and the .deb open instead of crashing at start, and push-to-talk
works on Wayland desktops (KDE, GNOME 48+, Hyprland). Hyprland needs one line in its config: see
the [README](https://github.com/MeilichM/Shreiber#type-yiddish-anywhere).
