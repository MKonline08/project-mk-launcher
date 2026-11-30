# Project MK Launcher

A launcher for VIctory builds. You can pick a build, play it, preload its shaders, update builds, add builds from GitHub and change game settings. It works with a controller.

## Install

1. Download `Project-MK-Launcher.exe` from the latest release.
2. Put it in its own folder on a drive with plenty of space, for example `D:\Project MK`. The builds you add go next to it, in a `Repos` folder, and each one needs about 10 GB.
3. Run it. It sets up its own `work` folder there.
4. The first time, it asks for your game folder, which is the one with `game_scarlett_master.exe` in it. It only reads that folder and never changes anything in it.
5. Go to **BUILDS**, then **ADD A BUILD**, and paste a build's GitHub link, for example `https://github.com/trustno1-coder/VIctory-NVIDIA`.
   - If the PC doesn't have the build tools yet (Git, Rust and Visual Studio Build Tools), the panel shows **INSTALL TOOLS**. That button installs them with winget, Windows' own installer, which takes 10 to 30 minutes.
   - The build then downloads, fetches NVIDIA's DLSS files and builds from source, which takes 10 to 20 minutes. Its card shows the progress.
6. Pick the build's card and press **PLAY**.

Each Windows user on the PC gets their own saves. When you close the launcher, it stays in the hidden icons by the clock and uses almost nothing. You can change that in Settings.

## Launcher updates

Each time the launcher checks for build updates (when it starts, and with CHECK FOR UPDATES), it also looks at this repo's latest release. If that release is newer than the running launcher, a **NEW LAUNCHER** card shows in the sidebar. Press **UPDATE** and it downloads the new exe, swaps it in and restarts, then deletes the old exe. Your settings, saves and builds stay as they are.

To put out an update:
1. Raise `version` in `Cargo.toml`, for example to 1.2.0.
2. Build it.
3. Make a GitHub release tagged `v1.2.0` with the exe attached.

## What's in here

- `src/main.rs` is the launcher (Rust: winit, softbuffer and tiny-skia).
- `embed/` holds the scripts built into the exe, which it unpacks into `work` on first start:
  - `mk-repos.ps1` checks for updates, updates, rebuilds, adds builds and installs the tools.
  - `launch-victorynvidia.ps1` starts VIctory-NVIDIA and the builds you add.
  - `launch-vibr.ps1` starts VI-BR-PORT.

## Build from source

```
cargo build --release
```

`build-launcher.ps1` does the same with a toolchain kept next to this folder.
