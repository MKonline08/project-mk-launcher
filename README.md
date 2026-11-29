# Project MK Launcher

A launcher for VIctory builds: pick a build, play, preload shaders, update or add builds from GitHub, and change game settings. Works with a controller.

## Use

Run `Project MK Launcher.exe`. The first time, it asks where your game folder is.

When you close it, it stays in the hidden icons by the clock and uses almost nothing. You can change that in Settings.

## Build from source

The launcher is written in Rust (winit, softbuffer, tiny-skia).

```
cargo build --release
```

`build-launcher.ps1` builds it with a local toolchain kept next to this folder (`..\work\toolchain` and `..\work\victory-env`).

## Updating and adding builds

`work\mk-repos.ps1` does the work behind CHECK FOR UPDATES, UPDATE, REBUILD and ADD A BUILD. It goes in a `work` folder next to the launcher exe, the same as here.
