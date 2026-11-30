# Project MK Launcher

A launcher for VIctory builds. You can pick a build, play it, preload its shaders, update builds, add builds from GitHub and change game settings. It works with a controller.

## Install

1. Download `Project-MK-Launcher.exe` from the latest release and run it.
2. It asks where to install. It suggests the drive with the most free space, for example `D:\Project MK`. Builds you add go there too, about 10 GB each.
3. Press **INSTALL**. It copies itself there and adds Start menu and desktop shortcuts. It also shows up in Windows' **Apps** list, which has an **Uninstall** button. After that, open it from the shortcut. You can delete the downloaded exe.
   - Running a downloaded exe again just opens the installed launcher. If the download is newer, it updates the installed one first.
   - Uninstalling removes the launcher and its shortcuts. Your builds, saves and backups stay in the folder.
   - A launcher set up before 1.4.0, in a folder with builds, turns itself into an install in that same folder.
4. The first time, it asks for your game folder, which is the one with `game_scarlett_master.exe` in it. It only reads that folder and never changes anything in it.
5. Go to **BUILDS**, then **ADD A BUILD**, and paste a build's GitHub link, for example `https://github.com/trustno1-coder/VIctory-NVIDIA`.
   - If the PC doesn't have the build tools yet (Git, Rust and Visual Studio Build Tools), the panel shows **INSTALL TOOLS**. That button installs them with winget, Windows' own installer, which takes 10 to 30 minutes.
   - The build then downloads, fetches NVIDIA's DLSS files and builds from source, which takes 10 to 20 minutes. Its card shows the progress.
6. Pick the build's card and press **PLAY**.

Each Windows user on the PC gets their own saves. When you close the launcher, it stays in the hidden icons by the clock and uses almost nothing. You can change that in Settings.

The first time you press PLAY, the launcher picks settings for your PC and preloads the build's shaders, then the game starts.

## Managing builds

Each build card has a **MANAGE** button. It opens a panel with:

- **Last run:** what went wrong, if anything, in plain words. For example: out of memory (0x8007000E), the graphics card stopped, a crash, or an error code. **OPEN LOG** opens the run's log.
- **Saves:**
  - **BACK UP NOW** makes a zip backup.
  - **RESTORE** puts a backup back.
  - **BRING IN SAVES** copies saves into the build. They can come from VIctory's own saves, another build, a folder or a zip.
  - A backup is also made before every update, rebuild, restore, import or delete. The last 10 are kept in the `backups` folder.
- **DELETE BUILD:** press it twice. It backs up the build's saves, then deletes the build's folder. A folder the launcher didn't make is only taken off the list.

## Memory warnings

- **Page file:** if it's small for your RAM, HOME shows **PAGE FILE TOO SMALL**. Click it for the steps, and it opens Windows' Virtual memory settings.
- **During play:** if memory gets nearly full, a note by the clock tells you to save and restart the game.
- **Shader workers:** the number is set from your RAM: 4 on 32 GB, 8 on 48 GB, 12 on 64 GB or more. A `VICTORY_PIPELINE_WORKERS=` line in `%LOCALAPPDATA%\victory\victory-settings.txt` overrides it.

## Settings

**GAME tab:** the F1 menu settings, plus **BEST SETTINGS FOR THIS PC**, which picks them from your card, screen and RAM and shows why. Nothing changes until you press SAVE.

**LAUNCHER tab:**
- what the X and PLAY do (the tray)
- how many old run logs to keep (10, 30 or all)
- where new builds go (pick a big drive, not a OneDrive folder)

The launcher remembers its folder for each Windows user. If you run a copy of the exe from somewhere else, it still finds your builds.

## Launcher updates

Each time the launcher checks for build updates (when it starts, and with CHECK FOR UPDATES), it also looks at this repo's latest release. If that release is newer than the running launcher, a **NEW LAUNCHER** card shows in the sidebar. Press **UPDATE** and it downloads the new exe, swaps it in and restarts, then deletes the old exe. Your settings, saves and builds stay as they are.

To put out an update:
1. Raise `version` in `Cargo.toml`, for example to 1.5.0.
2. Build it.
3. Make a GitHub release tagged `v1.5.0` with the exe attached.

## What's in here

- `src/main.rs` is the launcher (Rust: winit, softbuffer and tiny-skia).
- `embed/` holds the scripts built into the exe, which it unpacks into `work` on first start:
  - `mk-repos.ps1` checks for updates, updates, rebuilds, adds and deletes builds, backs up and brings in saves, and installs the tools.
  - `launch-victorynvidia.ps1` starts VIctory-NVIDIA and the builds you add.
  - `launch-vibr.ps1` starts VI-BR-PORT.

## Build from source

```
cargo build --release
```

`build-launcher.ps1` does the same with a toolchain kept next to this folder.
