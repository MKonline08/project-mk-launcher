> [!IMPORTANT]
> **You need your own game files.** Project MK does not include, download or share any game files. On first start you point it at your own copy of the game, which it only reads and never changes.

<div align="center">

<img src="docs/banner.png" alt="Project MK Launcher" width="100%">

<br>

[![Latest release](https://img.shields.io/github/v/release/MKonline08/project-mk-launcher?style=for-the-badge&label=version&color=f2c878&labelColor=140f26)](https://github.com/MKonline08/project-mk-launcher/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/MKonline08/project-mk-launcher/total?style=for-the-badge&color=f2c878&labelColor=140f26)](https://github.com/MKonline08/project-mk-launcher/releases)
![Windows](https://img.shields.io/badge/Windows-10%20%2F%2011-f2c878?style=for-the-badge&labelColor=140f26&logo=windows&logoColor=white)
![Controller](https://img.shields.io/badge/controller-ready-f2c878?style=for-the-badge&labelColor=140f26&logo=xbox&logoColor=white)
![Rust](https://img.shields.io/badge/built%20with-Rust-f2c878?style=for-the-badge&labelColor=140f26&logo=rust&logoColor=white)

### Add a build with one link. Update it with one click. Play it from the couch.

<a href="https://github.com/MKonline08/project-mk-launcher/releases/latest"><img src="https://img.shields.io/badge/%E2%AC%87%20%20DOWNLOAD%20PROJECT%20MK-f2c878?style=for-the-badge&labelColor=140f26" height="44" alt="Download"></a>

<sub>Get <b>Project-MK-Setup.exe</b> from the latest release · free · open source</sub>

<br><br>

<img src="docs/home.png" alt="Project MK Launcher home screen" width="88%">

</div>

<br>

## ✨ Why it's nice

<table>
<tr>
<td width="50%" valign="top">

### 🔗 Paste a link, get a build
Copy a build's GitHub link and paste it in. The launcher downloads it, compiles it on your PC and adds it to your list. If the build tools are missing, it installs those too.

</td>
<td width="50%" valign="top">

### ⚡ One-click updates
It checks every build when it starts, shows **what's new**, and backs up your saves before updating. The launcher updates itself too.

</td>
</tr>
<tr>
<td valign="top">

### 🎮 Made for a controller
The whole launcher works with an Xbox-style pad, so you can go from the couch to in-game without touching the mouse.

</td>
<td valign="top">

### 🧠 Best settings for your PC
It reads your graphics card, screen and RAM, then picks DLSS, console mode and frame generation for you. It also tells you *why* it picked each one.

</td>
</tr>
<tr>
<td valign="top">

### 💾 Your saves are safe
- Every build has its own saves, and so does every Windows user.
- Saves are backed up before every update, rebuild and delete.
- You can restore a backup or bring saves in from anywhere.

</td>
<td valign="top">

### 🧩 Works with any build
The launcher asks each build's own `victory.exe` what it can do, so new forks work too:
- whether it can preload, and with which commands (`preload`, or `shaders` and `warm`)
- whether it uses DLSS

Each card shows if the build is **preloaded**. If a build can preload and hasn't, a small tip next to PLAY suggests it, because the game loads quicker and stutters much less. No pop-ups: **×** hides the tip until the build changes.

</td>
</tr>
<tr>
<td valign="top">

### 🟢 DLSS for every build
NVIDIA's DLSS files are fetched once and shared by every build that supports DLSS. They come from NVIDIA's own GitHub, and only files signed by NVIDIA are kept. If they're missing, the card says so and **GET DLSS** fixes it, so DLSS never turns off silently.

</td>
<td valign="top">

### ⏹️ Close a stuck game
**CLOSE GAME** (one press) on HOME, on the build's card or in the tray menu closes the game. So does **Ctrl+Shift+F12**, even when the game is frozen over everything.
- It closes the game the way its own X does, so it can finish a save.
- If the game hangs, it's forced closed after a few seconds and anything left running is cleaned up.
- If the game's own X or Alt+F4 gets stuck while closing, the launcher ends it after 10 seconds.
- Closed runs aren't counted as crashes.

</td>
</tr>
<tr>
<td valign="top">

### 📊 Performance overlay
<img src="docs/overlay.png" width="100%" alt="Performance overlay">

**SETTINGS > DISPLAY > OVERLAY** shows a clean overlay in the game's corner, the same on every build:
- **FPS:** the big number, **with frame generation** when it's on, plus the average and a 60-second graph
- **DETAILED** adds CPU, GPU, RAM and video memory %, frame time, and whether the CPU or GPU is the limit
- **Warnings** appear only when they matter: RAM full or paging to disk, pipelines still being made, DLSS files missing

**Ctrl+Shift+F10** hides or shows it in game. Every run also saves its numbers to `perf.csv`, so you can compare builds and settings.

</td>
<td valign="top">

### 🖥️ Full screen on any build
**SETTINGS > DISPLAY:** play in **a window** or **full screen** (borderless). The launcher sets each build's own full-screen switch, so it works whichever build you play.

**PATCH NOTES** in the sidebar shows what changed in each version. The launcher checks for a new version every 15 minutes.

</td>
</tr>
<tr>
<td valign="top">

### 🩺 Problems in plain words
If the game crashes, it tells you why, for example *"out of memory"* or *"the graphics card stopped"*. It also warns you before the page file becomes a problem.

</td>
<td valign="top">

### 🔒 Hands off your game
It **only reads** your game folder. It never changes, moves or uploads anything in it.

</td>
</tr>
<tr>
<td colspan="2" valign="top" align="center">

### 🪶 Light as air
Close it and it waits in the tray at **0% CPU**. Press PLAY and it gets out of the way until you're done.

</td>
</tr>
</table>

<br>

## 🚀 Get going in 4 steps

<table>
<tr>
<td width="50%" valign="top">

**1 · Install**

Download **`Project-MK-Setup.exe`** from the [latest release](https://github.com/MKonline08/project-mk-launcher/releases/latest) and run it.

1. Pick a folder on a big drive. Each build is about 10 GB.
2. Press **Install**, then **Finish**.

You get desktop and Start menu shortcuts, and it shows in Windows' Apps list like any other app.

</td>
<td width="50%"><img src="docs/setup.png" alt="Setup"></td>
</tr>
<tr>
<td valign="top">

**2 · Point it at your game**

On first start, pick the folder that has `game_scarlett_master.exe` in it. That's all it needs from you.

</td>
<td><img src="docs/first.png" alt="Choose game folder"></td>
</tr>
<tr>
<td valign="top">

**3 · Add a build**

1. Go to **BUILDS**, then **ADD A BUILD**.
2. Paste a link, for example:
   ```
   https://github.com/trustno1-coder/VIctory-NVIDIA
   ```

The first time, **INSTALL TOOLS** sets up Git, Rust and Visual Studio Build Tools with winget, Windows' own installer. That takes 10 to 30 minutes, once. Compiling the build then takes 10 to 20 minutes.

</td>
<td><img src="docs/add.png" alt="Add a build"></td>
</tr>
<tr>
<td valign="top">

**4 · Press PLAY**

The first run picks settings for your PC and preloads the shaders, so later runs start faster and stutter less.

</td>
<td><img src="docs/builds.png" alt="Builds"></td>
</tr>
</table>

> [!TIP]
> If Windows says *"Windows protected your PC"*, click **More info**, then **Run anyway**. The app isn't code-signed yet (signing costs money), so Windows doesn't recognize it.

<br>

## 🎮 Controller

<div align="center">

| | | | | |
|:---:|:---:|:---:|:---:|:---:|
| **Ⓐ** | **Ⓑ** | **LB / RB** | **Ⓨ** | **☰ Start** |
| Select | Back | Switch pages | Settings | **Play** |

</div>

<br>

## ⚙️ Settings

<img src="docs/settings.png" align="right" width="48%" alt="Settings">

**GAME:** the same settings as the in-game F1 menu.
- Console mode (Series S or Series X)
- DLSS quality
- Frame generation (RTX 40 and newer)
- Output size
- FPS cap

Hit **BEST SETTINGS FOR THIS PC** and it fills them in for you, with the reasons. Nothing changes until you press **SAVE**.

**DISPLAY:**
- A window or full screen (on any build)
- The performance overlay: off, FPS, or detailed

**LAUNCHER:**
- Hide to the tray, or close for real
- How many run logs to keep
- Where new builds go

**MANAGE** (on every build card):
- What went wrong last run, and the log
- Back up, restore or bring in saves
- Delete the build (your saves are backed up first)

<br clear="right">

<br>

## 🛠️ Troubleshooting

<details>
<summary><b>Black screen or freezing after a while (32 GB of RAM or less)</b></summary>
<br>
Your page file is probably too small. HOME shows <b>PAGE FILE TOO SMALL</b> when it is. Click it and the launcher walks you through the fix and opens the right Windows setting.
</details>

<details>
<summary><b>A build won't compile</b></summary>
<br>

- Open **MANAGE**, then **OPEN LOG**, to see the reason.
- Check that **INSTALL TOOLS** finished.
- Check that the builds drive has at least 15 GB free.
</details>

<details>
<summary><b>"That folder is in OneDrive"</b></summary>
<br>
OneDrive would upload every build, about 10 GB each. Pick a folder outside it, for example <code>D:\Project MK</code>.
</details>

<details>
<summary><b>The game froze (0 fps or a black screen)</b></summary>
<br>
Press <b>Ctrl+Shift+F12</b>, or use <b>CLOSE GAME</b> in the launcher or in the tray menu. It closes the game and cleans up what's left running, so the build can be updated right after. If the game's own X gets stuck, the launcher ends it by itself after 10 seconds.
</details>

<details>
<summary><b>DLSS seems off in a build I added</b></summary>
<br>
The build's card says <b>DLSS FILES MISSING</b> when NVIDIA's files aren't on the PC. Press <b>GET DLSS</b> to download them once, about 70 MB, for every build. If SETTINGS says <i>"This build has no DLSS"</i>, that build doesn't support it.
</details>

<details>
<summary><b>I closed it and now it won't open</b></summary>
<br>
It's waiting in the tray. Click <b>^</b> by the clock and look for the gold <b>MK</b>. Starting it again brings it back too.
</details>

<details>
<summary><b>How do I uninstall it?</b></summary>
<br>
Go to Windows Settings, then <b>Apps</b>, then <b>Project MK Launcher</b>, then <b>Uninstall</b>. Your builds, saves and backups stay in the install folder, so delete it yourself if you want them gone.
</details>

<details>
<summary><b>Something else</b></summary>
<br>
<a href="https://github.com/MKonline08/project-mk-launcher/issues">Open an issue</a>. Say what you see and paste the <b>OPEN LOG</b> text.
</details>

<br>

## 🧑‍💻 For developers

<details>
<summary><b>Build from source · repo layout · releasing</b></summary>
<br>

| Path | What |
|---|---|
| `src/main.rs` | The launcher. Rust with winit, softbuffer and tiny-skia, and no web view. |
| `embed/` | PowerShell scripts built into the exe and unpacked into `work\` (updates, builds, saves, tools, launching). |
| `setup/` | The installer: native Windows controls, with the launcher packed inside. |

```powershell
cargo build --release                 # the launcher
cd setup; cargo build --release       # the installer (build the launcher first)
```

`build-launcher.ps1` and `setup/build-setup.ps1` do the same with a toolchain kept next to the repo. The setup script also adds the icon and version info.

**Releasing**
1. Bump `version` in `Cargo.toml`.
2. Build the launcher, then the setup.
3. Tag `vX.Y.Z`.
4. Attach `Project-MK-Launcher.exe` **first**, then `Project-MK-Setup.exe`. In-app updates download the launcher exe.

**Files on a PC:** `%LOCALAPPDATA%\ProjectMK\` holds the launcher settings, the game folder and `start-log.txt`. `%LOCALAPPDATA%\victory\victory-settings.txt` holds the game settings.
</details>

<br>

---

<div align="center">
<sub>
Fan-made and not affiliated with or endorsed by any game publisher or NVIDIA.<br>
No game code or game files are included. Builds compile from their own public source on your PC.
</sub>
<br><br>
<img src="https://img.shields.io/badge/MK-f2c878?style=for-the-badge&labelColor=140f26" alt="MK">
</div>
