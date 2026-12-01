# Runs the from-source trustno1-coder VIctory-NVIDIA build with the game files read-locked and checked afterwards.
# Own cache/data folders (pipeline library is keyed by shader hash only, never share with other builds).
# Settings = its scripts\play-foxhound.ps1 base set (29 Nov, 55d06914; 27 Nov 63b902f before; previous build 0cef07e kept in target\release\backup-0cef07e) with -SeriesS (1280x720 inside: the 8 GB choice),
# DLSS off and no frame generation (both need downloads: not fetched), MFG Unlocker forced off (third-party DLL).
# -Warm: `victory preload <game folder>` (shaders ahead, reads the game folder only) instead of playing.
# -Extra "VICTORY_X=1,VICTORY_Y=2": one-off settings for A/B tests.
# -Dlss: DLSS mode (NVIDIA's signed Streamline/DLSS files from Get-NVIDIA-DLSS.cmd).
#   On Series S: performance = 960x540 inside, balanced = 1113x626, quality = 1280x720, off = the title's own upscaler.
param([int]$Seconds = 0, [string]$Console = 'series-s', [switch]$Warm, [string]$Extra = '',
      [ValidateSet('off', 'dlaa', 'quality', 'balanced', 'performance', 'ultraperformance')][string]$Dlss = 'performance',
      [string]$Base = $PSScriptRoot, [string]$Repo = '', [switch]$PreloadFirst)
$limit = if ($Seconds -le 0) { [double]::MaxValue } else { $Seconds }
$ErrorActionPreference = 'Stop'
# -Base / -Repo: a fork added in the launcher's REPOS panel (own cache, data and runs under -Base).
$base = $Base
$repo = if ($Repo) { $Repo } else { Join-Path $base 'VIctory-NVIDIA' }
# Game folder chosen in Project MK Launcher (first start); read-only use.
$gameFolderFile = Join-Path $env:LOCALAPPDATA 'ProjectMK\game-folder.txt'
$source = if (Test-Path $gameFolderFile) { (Get-Content $gameFolderFile -Raw).Trim().TrimStart([char]0xFEFF) } else { '' }
if (-not $source -or -not (Test-Path -LiteralPath $source)) { throw 'No game folder chosen yet: pick it in Project MK Launcher (BUILDS > GAME FOLDER).' }
$game = Join-Path $source 'game_scarlett_master.exe'
$victory = Join-Path $repo 'target\release\victory.exe'
$stamp = Get-Date -Format yyyyMMdd-HHmmss
$run = Join-Path $base "runs\run-$stamp"
New-Item -ItemType Directory -Force $run, (Join-Path $base 'data\cache') | Out-Null
# Each Windows user has their own saves: data\users\<user>. The first time, it starts as a copy
# of the shared saves (data\data) so nobody loses progress; after that each user's saves are their own.
function Get-UserData([string]$dataRoot) {
    $name = $env:USERNAME -replace '[^\w.-]', '_'
    if (-not $name) { $name = 'default' }
    $mine = Join-Path $dataRoot "users\$name"
    if (-not (Test-Path -LiteralPath $mine)) {
        $tmp = "$mine.copying"
        Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
        New-Item -ItemType Directory -Force $tmp | Out-Null
        $shared = Join-Path $dataRoot 'data'
        if (Test-Path -LiteralPath $shared) {
            foreach ($title in Get-ChildItem -LiteralPath $shared -Directory) {
                $to = New-Item -ItemType Directory -Force (Join-Path $tmp $title.Name)
                # crash dumps and temp files stay behind
                Get-ChildItem -LiteralPath $title.FullName | Where-Object { $_.Name -ne 'temp' -and $_.Name -ne 'crashes.log' } | Copy-Item -Destination $to.FullName -Recurse -Force
            }
        }
        Rename-Item -LiteralPath $tmp -NewName (Split-Path $mine -Leaf)
        Write-Host "Saves for $name made from the shared ones: $mine"
    }
    $mine
}
$dataDir = Get-UserData (Join-Path $base 'data')

# F1 menu: what it saved, applied over this script's defaults at every start (same file and rules as
# `victory play`, apps\victory\src\play.rs settings()). The menu writes %LOCALAPPDATA%\victory\victory-settings.txt.
$preloadAsked = $env:VICTORY_PRELOAD -eq '1'     # F1 "PRELOAD SHADERS" restarts us with this set
# -PreloadFirst (the launcher's PLAY): a build never preloaded preloads its shaders first, then plays.
if ($PreloadFirst -and -not $Warm -and -not (Get-ChildItem -LiteralPath (Join-Path $base 'runs') -Directory -ErrorAction SilentlyContinue |
        Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'warm-shaders.log') })) {
    $preloadAsked = $true
    "First PLAY of this build: preloading its shaders first, then the game starts."
}
# Pipeline workers by RAM: each builds shaders at once and takes memory; 12 ran a 32 GB PC out of
# memory (black screen, 0x8007000E). A VICTORY_PIPELINE_WORKERS line in the settings file wins.
$ramGB = [math]::Round((Get-CimInstance Win32_ComputerSystem -ErrorAction SilentlyContinue).TotalPhysicalMemory / 1GB)
$workers = if ($ramGB -ge 60) { 12 } elseif ($ramGB -ge 44) { 8 } elseif ($ramGB -ge 28) { 4 } else { 2 }
$menuFile = Join-Path $env:LOCALAPPDATA 'victory\victory-settings.txt'
$menu = [ordered]@{}
if (Test-Path $menuFile) {
    foreach ($line in Get-Content $menuFile) { if ($line -match '^\s*(VICTORY_[A-Z0-9_]+)\s*=(.*)$') { $menu[$Matches[1]] = $Matches[2].Trim() } }
}
if ($menu['VICTORY_MENU_CONSOLE'] -in 'series-s', 'series-x') { $Console = $menu['VICTORY_MENU_CONSOLE'] }
$res = '1440'
if ($menu['VICTORY_MENU_RES'] -in '1440', '1080to1440', '4k') { $res = $menu['VICTORY_MENU_RES'] }
if ($menu['VICTORY_MENU_DLSS'] -in 'off', 'dlaa', 'quality', 'balanced', 'performance', 'ultraperformance') { $Dlss = $menu['VICTORY_MENU_DLSS'] }
$sSizes = @{ '1080' = 'dlaa'; '720' = 'quality'; '626' = 'balanced'; '540' = 'performance' }
$sRes = $menu['VICTORY_MENU_S_RES']
if (-not $sRes -or -not $sSizes.ContainsKey($sRes)) { $sRes = ($sSizes.Keys | Where-Object { $sSizes[$_] -eq $Dlss } | Select-Object -First 1) }
if (-not $sRes) { $sRes = '720' }
if ($Console -eq 'series-s' -and $Dlss -ne 'off') { $Dlss = $sSizes[$sRes] }   # Series S picture row = DLSS mode
# Series S + DLAA (1920x1080 scene) crashes this PC in the boot screens (0x80000003 at victory-image+0x2219650,
# runs 230638 and 230659 on 27 Nov); quality (720) runs. Fall back rather than leave the game unable to start.
if ($Console -eq 'series-s' -and $Dlss -eq 'dlaa') { "DLAA on Series S crashes on this PC: using DLSS quality (720p) instead."; $Dlss = 'quality'; $sRes = '720' }
# Frame generation: 0 off, 2 to 6 frames shown per frame drawn (an older file's 1 means 2).
$fgTimes = 0
if ($menu['VICTORY_MENU_FRAMEGEN'] -match '^[1-6]$') { $fgTimes = [math]::Max(2, [int]$menu['VICTORY_MENU_FRAMEGEN']) }
$fgAsked = $fgTimes  # (cards without DLSS frame generation get FSR 3 frame generation for it, below)
$fps = 1000
if ($menu['VICTORY_MENU_FPS'] -match '^\d+$' -and [int]$menu['VICTORY_MENU_FPS'] -ge 1 -and [int]$menu['VICTORY_MENU_FPS'] -le 1000) { $fps = [int]$menu['VICTORY_MENU_FPS'] }
"F1 settings: $(if (Test-Path $menuFile) { $menuFile } else { 'none saved yet' }) -> console $Console, DLSS $Dlss, fps cap $fps"

$before = @(Get-ChildItem -LiteralPath $source -File -Recurse | Select-Object FullName,Length,LastWriteTimeUtc)
$locks = [System.Collections.Generic.List[System.IDisposable]]::new()
try {
    foreach ($f in $before) { $locks.Add([System.IO.File]::Open($f.FullName,'Open','Read','Read')) }
    "Holding read locks on $($locks.Count) original game files."
    Get-ChildItem Env:VICTORY_* | ForEach-Object { Remove-Item "Env:$($_.Name)" }
    $settings = @{
        VICTORY_GAME_DIR = $source
        VICTORY_CACHE_DIR = Join-Path $base 'data\cache'; VICTORY_DATA_DIR = $dataDir
        VICTORY_MFG_UNLOCKER = '0'                      # never fetch/load the third-party MFG Unlocker DLL
        # play-foxhound.ps1 base set
        VICTORY_THIN = '1'; VICTORY_JOIN_PARTS = '8'; VICTORY_RELAY_COPY = '1'; VICTORY_WIDE_BACK = '1'
        VICTORY_CARD_REHASH_RUNS = '1'; VICTORY_JOIN_COPIES = '1'; VICTORY_CARD_STEPS = '2'
        VICTORY_CARD_BUFFERS_MIN_KB = '64'; VICTORY_INDIRECT_WINDOW = '1'; VICTORY_INDIRECT_BATCH = '2'
        VICTORY_UPLOAD_AHEAD = '1'; VICTORY_SHOW_AFTER = '1'; VICTORY_MAP_THREADS = '1'
        VICTORY_WC_NO_BACK = '1'; VICTORY_WC_NO_BACK_MIN_KB = '1024'
        VICTORY_SOFT_VIEWS = 'copies'
        VICTORY_TEXTURE_POOL = '1'; VICTORY_RIPE_BLOCKS = '0'; VICTORY_TEXTURE_NO_WAIT = '1'; VICTORY_TEXTURE_CATCHUP = '0'
        VICTORY_TEXTURE_STAGE_MS = '32'; VICTORY_LEVELS_ON_DEMAND = 'auto'
        VICTORY_PRELUDE_UPLOADS = '1'; VICTORY_SHOW_NEW_LATER = '1'; VICTORY_POOL_SMALL = '1'; VICTORY_TABLED_REREAD = '1'
        VICTORY_QUEUE_HOST_TEXTURES = '0'
        VICTORY_HEAP_SYNC_FIRST = '1'; VICTORY_SYNC_IN_PLACE = '1'; VICTORY_SPANS_QUICK = '1'; VICTORY_SYNC_FINE = '1'
        VICTORY_HEAP_SYNC_AT_SUBMIT = '1'
        VICTORY_AMBIENT = '0.8'; VICTORY_AMBIENT_AIR = '1.5'; VICTORY_AMBIENT_SPECULAR = '1'
        VICTORY_EARLY_DEPTH = '1'
        VICTORY_LEAVE_OUT = '02384a60fda6f2d0,731a39171b568298'
        VICTORY_PIPELINE_BOOK = '1'
        # 29 Nov combine (55d06914) base set additions; pipeline workers by RAM (above)
        VICTORY_TEXSPK_PASS_MS = '8'; VICTORY_PASSES_HOT = '1'; VICTORY_HELPER_PRIORITY = '1'
        VICTORY_PIPELINE_LOWEST = '0'; VICTORY_PIPELINE_WORKERS = [string]$workers; VICTORY_PIPELINE_SLOW = '0'
        # Memory stack (on by default upstream since 63b902f): unused texture slots given back, allocators trimmed, small buffers packed
        VICTORY_SLOT_EVICT = '1'; VICTORY_ALLOCATOR_TRIM = '1'; VICTORY_BUDGET_PACK = '1'
        RUST_LOG = 'info'
    }
    # NVIDIA's DLSS files: the build's own, else the launcher's shared copy (<root>\nvidia-sdk, from -GetDlss),
    # else any other build's. Any build whose source reads VICTORY_STREAMLINE_DIR uses them.
    $roots = @()
    $homeFile = Join-Path $env:LOCALAPPDATA 'ProjectMK\launcher-home.txt'
    if (Test-Path $homeFile) { $roots += (Get-Content $homeFile -Raw).Trim().TrimStart([char]0xFEFF) }
    $inst = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\ProjectMKLauncher' -ErrorAction SilentlyContinue).InstallLocation
    if ($inst) { $roots += $inst }
    if ((Split-Path $PSScriptRoot -Leaf) -eq 'work') { $roots += Split-Path $PSScriptRoot -Parent }
    $slTry = @((Join-Path $repo 'nvidia-sdk\Streamline\bin\x64'), (Join-Path $base 'nvidia-sdk\Streamline\bin\x64'))
    foreach ($rt in ($roots | Where-Object { $_ } | Select-Object -Unique)) {
        $slTry += Join-Path $rt 'nvidia-sdk\Streamline\bin\x64'
        $rows = Join-Path $rt 'work\launcher-repos.txt'
        if (Test-Path -LiteralPath $rows) { foreach ($l in Get-Content -LiteralPath $rows) { $f = $l.Split('|'); if ($f.Count -ge 4 -and -not $l.StartsWith('#')) { $slTry += Join-Path $f[1] 'nvidia-sdk\Streamline\bin\x64' } } }
    }
    $sl = $slTry | Where-Object { Test-Path -LiteralPath (Join-Path $_ 'sl.interposer.dll') } | Select-Object -First 1
    if ($Dlss -ne 'off' -and -not $sl) {
        # never quietly: the launcher's build card shows DLSS FILES MISSING with a button to get them
        "DLSS $Dlss was chosen, but NVIDIA's DLSS files were not found: running without DLSS. Get them with FETCH on the build's card."
        Set-Content -LiteralPath (Join-Path $run 'dlss-missing.txt') "DLSS $Dlss chosen; looked in: $($slTry -join '; ')"
    }
    if ($Dlss -ne 'off' -and $sl) {
        $settings.VICTORY_DLSS = '1'; $settings.VICTORY_DLSS_MODE = $Dlss; $settings.VICTORY_STREAMLINE_DIR = $sl
        "DLSS $Dlss on."
        # Frame generation (as play.rs settings()): DLSS frame generation needs an RTX 40 or newer, and
        # never with DLAA. On older cards it stays off and is not made ready (that costs frame rate).
        $gpu = (Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | Where-Object Name -match 'NVIDIA' | Select-Object -First 1).Name
        if ($fgTimes -ge 2 -and $Dlss -ne 'dlaa' -and $gpu -match 'RTX\s*(40|50)\d\d') {
            $settings.VICTORY_FRAMEGEN = '1'; $settings.VICTORY_FRAMEGEN_X = [string]$fgTimes
            $settings.VICTORY_TEXTURE_ROOM_PERCENT = '80'; $settings.VICTORY_FRAMEGEN_ROOM_RESERVE = '1'
            "Frame generation on: ${fgTimes}x ($gpu)."
        } else {
            if ($fgTimes -ge 2) { "Frame generation off: needs an RTX 40 or newer and DLSS (not DLAA). Card: $gpu" }
            $fgTimes = 0
        }
    } else { $Dlss = 'off'; $fgTimes = 0; "DLSS off." }
    # AMD FSR 3 frame generation (launcher SETTINGS > FRAME GENERATION on a card without DLSS frame generation): any card, for builds whose source
    # reads VICTORY_FSR_FRAMEGEN, when DLSS frame generation is not on. AMD's signed DLLs: the build's own
    # fidelityfx folder, else the launcher's shared <root>\amd-fidelityfx (from mk-repos -GetFsr).
    if ($fgAsked -ge 2 -and -not $settings.ContainsKey('VICTORY_FRAMEGEN')) {
        $fsrBuild = Get-ChildItem -LiteralPath (Join-Path $repo 'crates') -Recurse -Filter *.rs -ErrorAction SilentlyContinue |
            Select-String -Pattern 'VICTORY_FSR_FRAMEGEN' -List -ErrorAction SilentlyContinue | Select-Object -First 1
        $fsrTry = @((Join-Path $repo 'fidelityfx'), (Join-Path $base 'amd-fidelityfx')) + ($roots | Where-Object { $_ } | Select-Object -Unique | ForEach-Object { Join-Path $_ 'amd-fidelityfx' })
        $fsr = $fsrTry | Where-Object { (Test-Path -LiteralPath (Join-Path $_ 'amd_fidelityfx_loader_dx12.dll')) -and (Test-Path -LiteralPath (Join-Path $_ 'amd_fidelityfx_framegeneration_dx12.dll')) } | Select-Object -First 1
        if (-not $fsrBuild) { "FSR 3 frame generation: this build does not have it." }
        elseif (-not $fsr) {
            "FSR 3 frame generation was chosen, but AMD's files were not found. Looked in: $($fsrTry -join '; ')"
            Set-Content -LiteralPath (Join-Path $run 'fsr-missing.txt') "looked in: $($fsrTry -join '; ')"
        } else {
            $settings.VICTORY_FSR_FRAMEGEN = '1'; $settings.VICTORY_FIDELITYFX_DIR = $fsr
            "FSR 3 frame generation on ($fsr)."
        }
    }
    if ($Console -ne 'series-s') {
        if ($res -eq '1440') { $settings.VICTORY_NATIVE_1440P = '1' } elseif ($res -eq '1080to1440') { $settings.VICTORY_RENDER_1080P = '1' }
    }
    # Since 55d06914 the title gets its own frame interval, so game time follows real time (with only our clock set,
    # each frame moved game time 1/30 s). No cap (1000): the title paced at 59, as play-foxhound.ps1 does.
    if ($fps -ge 1000) { $settings.VICTORY_FRAME_INTERVAL_MS = '0'; $settings.VICTORY_TITLE_FPS = '59' }
    else { $settings.VICTORY_FRAME_INTERVAL_MS = ([math]::Round(1000 / $fps, 3)).ToString([Globalization.CultureInfo]::InvariantCulture) }
    # The menu's other lines are the layer's switches themselves (an empty value: unset).
    foreach ($k in $menu.Keys) {
        if ($k -like 'VICTORY_MENU_*') { continue }
        if ($menu[$k] -eq '') { $settings.Remove($k) } else { $settings[$k] = $menu[$k] }
    }
    "Pipeline workers: $($settings.VICTORY_PIPELINE_WORKERS) $(if ($menu.Contains('VICTORY_PIPELINE_WORKERS')) { '(from the settings file)' } else { "(for $ramGB GB of RAM)" })"
    if ($settings.VICTORY_MOUSE_CAPTURE -eq '1' -and -not $settings.ContainsKey('VICTORY_MOUSE_WARP')) { $settings.VICTORY_MOUSE_WARP = '1' }
    # Mouse and keyboard (F1, MOUSE AND KEYBOARD = VICTORY_MNK=1; since 9ce3cf9): keys and sensitivity in
    # %LOCALAPPDATA%\victory\bindings.ini, written from the repo's defaults the first time (as `victory play` does).
    if ($settings.VICTORY_MNK -eq '1' -and -not $settings.ContainsKey('VICTORY_MNK_BINDINGS')) {
        $bind = Join-Path $env:LOCALAPPDATA 'victory\bindings.ini'
        if (-not (Test-Path $bind)) { Copy-Item (Join-Path $repo 'bindings.ini') $bind }
        $settings.VICTORY_MNK_BINDINGS = $bind
        "Mouse and keyboard on: keys and sensitivity in $bind"
    }
    # Builds that turn keyboard and mouse into a stand-in pad read VICTORY_CONTROLS_FILE (others ignore it).
    # Without the file they fall back to their own defaults: the mouse at 1200 counts/s = full stick (far too fast
    # on a gaming mouse) and Z/C to aim and shoot. One file for every build, kept per PC; edits are kept, and the
    # game reads it again within half a second of a change.
    if (-not $settings.ContainsKey('VICTORY_CONTROLS_FILE')) {
        $ctl = Join-Path $env:LOCALAPPDATA 'ProjectMK\controls.txt'
        if (-not (Test-Path -LiteralPath $ctl)) {
            New-Item -ItemType Directory -Force (Split-Path $ctl) | Out-Null
            @(
                '# Project MK keyboard and mouse controls. Each line: <pad button> <key> [<key>] (Windows key codes in hex).'
                '# 01 left mouse, 02 right mouse, 04 middle mouse, 10 Shift, 11 Ctrl. The game re-reads this file while it runs.'
                'mouse 1', 'sensitivity 0.35', 'invert_y 0', 'deadzone 0.15'
                'menu 1B', 'view 09 4D', 'a 0D 20', 'b 08 52', 'x 10 58', 'y 46 59'
                'up 26', 'down 28', 'left 25', 'right 27', 'lb 51', 'rb 45', 'ls 11', 'rs 56 04'
                'lt 02 5A', 'rt 01 43', 'move_up 57', 'move_down 53', 'move_left 41', 'move_right 44'
                'look_up 49', 'look_down 4B', 'look_left 4A', 'look_right 4C'
            ) | Set-Content -LiteralPath $ctl -Encoding ascii
        }
        $settings.VICTORY_CONTROLS_FILE = $ctl
    }
    # For the menu: where it saves, how "SAVE AND RESTART" starts us again, and the current choices.
    $settings.VICTORY_MENU_FILE = $menuFile
    $settings.VICTORY_MENU_PLAY = $PSCommandPath
    # an added build restarts with its own folders (without them, F1 SAVE AND RESTART ran the default build)
    $q = { param($s) "'" + ($s -replace "'", "''") + "'" }
    $settings.VICTORY_MENU_ARGS = if ($Repo) { "-Base $(& $q $base) -Repo $(& $q $Repo)" } else { '' }
    $settings.VICTORY_MENU_CONSOLE = $Console
    $settings.VICTORY_MENU_RES = $res
    $settings.VICTORY_MENU_S_RES = if ($Dlss -ne 'off') { $sRes } else { '720' }
    $settings.VICTORY_MENU_DLSS = $Dlss
    $settings.VICTORY_MENU_FRAMEGEN = [string]$fgTimes
    $settings.VICTORY_MENU_FG_TYPE = 'auto'
    $settings.VICTORY_MENU_FPS = [string]$fps
    foreach ($kv in ($Extra -split ',' | Where-Object { $_ })) { if ($kv -match '^(VICTORY_[A-Z0-9_]+)=(.*)$') { $settings[$Matches[1]] = $Matches[2] } else { "ignored -Extra '$kv'" } }
    foreach ($k in $settings.Keys) { Set-Item "Env:$k" $settings[$k] }
    $settings | ConvertTo-Json | Set-Content (Join-Path $run 'settings.json')
    if ($Warm -or $preloadAsked) {
        # Any build: what it can preload with is asked from its own victory.exe (--help), not assumed.
        #   preload          -> `preload <game folder>` (shaders and pipelines)
        #   shaders (+ warm) -> `shaders <game folder>`, then `warm` (pipelines earlier runs wrote down)
        #   none             -> nothing to do: shaders are made while playing
        $ErrorActionPreference = 'Continue'
        $cmds = @(& $victory --help 2>&1 | ForEach-Object { if ("$_" -match '^\s{2}([a-z][a-z0-9-]*)\s{2,}') { $Matches[1] } })
        $kind = if ('preload' -in $cmds) { 'preload' } elseif ('shaders' -in $cmds) { if ('warm' -in $cmds) { 'shaders+warm' } else { 'shaders' } } elseif ('warm' -in $cmds) { 'warm' } else { 'none' }
        $wlog = Join-Path $run 'warm-shaders.log'
        $ok = $true
        Push-Location $repo
        try {
            switch ($kind) {
                'preload' {
                    "Preloading shaders and pipelines from the game folder (read only) ..."
                    & $victory preload $source 2>&1 | ForEach-Object { "$_" } | Tee-Object $wlog | Select-Object -Last 5
                    $ok = $LASTEXITCODE -eq 0
                }
                'none' {
                    $msg = "This build has no preload command: its shaders are made while you play, so the first minutes stutter."
                    $msg; Set-Content -LiteralPath $wlog $msg
                }
                default {
                    if ($kind -like 'shaders*') {
                        "Translating every shader into the cache (read only) ..."
                        & $victory shaders $source 2>&1 | ForEach-Object { "$_" } | Tee-Object $wlog | Select-Object -Last 5
                        $ok = $LASTEXITCODE -eq 0
                    }
                    if ($kind -like '*warm') {
                        # Only the pipelines earlier runs drew with (as `preload` does by default), when the build
                        # can (`warm --used`) and runs have written that list; every pipeline ever seen can be 80,000+.
                        $warmHelp = (& $victory warm --help 2>&1 | ForEach-Object { "$_" }) -join "`n"
                        $list = Get-ChildItem -LiteralPath (Join-Path $base 'data\cache') -Recurse -Depth 2 -Filter 'early-pipelines.txt' -ErrorAction SilentlyContinue | Select-Object -First 1
                        if ($warmHelp -match '--used' -and $list) {
                            "Making the pipelines earlier runs drew with ..."
                            & $victory warm --used 2>&1 | ForEach-Object { "$_" } | Tee-Object $wlog -Append | Select-Object -Last 5
                            $ok = $ok -and $LASTEXITCODE -eq 0
                        } elseif ($warmHelp -match '--used') {
                            "No run has written down its pipelines yet: they are made after your first play (preload again then)."
                        } else {
                            "Making the pipelines earlier runs wrote down ..."
                            & $victory warm 2>&1 | ForEach-Object { "$_" } | Tee-Object $wlog -Append | Select-Object -Last 5
                            $ok = $ok -and $LASTEXITCODE -eq 0
                        }
                    }
                }
            }
        } finally { Pop-Location }
        # For the launcher's build card: done or failed, for which exe and driver (either changing means preload again).
        $sum = (Get-Content -LiteralPath $wlog -ErrorAction SilentlyContinue | Where-Object { "$_".Trim() -match '\d' } | Select-Object -Last 1)
        $sum = (("$sum" -replace '\x1b\[[0-9;]*[A-Za-z]', '' -replace '[|\r\n]', ' ') -split ' \(|; ')[0].Trim()
        if ($sum.Length -gt 90) { $sum = $sum.Substring(0, 90) }
        $driver = (Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | Sort-Object { $_.Name -notmatch 'NVIDIA' } | Select-Object -First 1).DriverVersion
        $state = if ($kind -eq 'none') { 'none' } elseif ($ok) { 'ok' } else { 'failed' }
        Set-Content -LiteralPath (Join-Path $base 'preload-state.txt') "$state|$((Get-Item -LiteralPath $victory).LastWriteTimeUtc.Ticks)|$driver|$sum|$(Get-Date -Format o)|$kind"
        "Preload $(if ($state -eq 'failed') { 'FAILED' } else { 'done' }) at $(Get-Date -Format T)."
        if (-not $preloadAsked) { return }
        "Now starting the game."
    }
    $p = Start-Process -FilePath $victory -WorkingDirectory $repo `
        -ArgumentList @('run', ('"' + $game + '"'), '--console', $Console, '--execute') `
        -RedirectStandardOutput (Join-Path $run 'stdout.log') -RedirectStandardError (Join-Path $run 'stderr.log') -PassThru
    $null = $p.Handle   # kept open so the exit code can be read when it ends (else it reads empty)
    "Started pid $($p.Id) at $(Get-Date -Format T)."
    $start = Get-Date
    while (-not $p.HasExited -and ((Get-Date) - $start).TotalSeconds -lt $limit) { Start-Sleep -Seconds 1 }
    $expired = -not $p.HasExited
    if ($expired) { Stop-Process -Id $p.Id -Force; $p.WaitForExit() }
    # CLOSE GAME in the launcher leaves a mark first: then this run was closed by the player, not a crash.
    $closing = Join-Path $env:LOCALAPPDATA 'ProjectMK\closing-game.txt'
    $byPlayer = (Test-Path -LiteralPath $closing) -and (Get-Item -LiteralPath $closing).LastWriteTime -gt $start
    if (Test-Path -LiteralPath $closing) { Remove-Item -LiteralPath $closing -Force -ErrorAction SilentlyContinue }
    @{ exitCode = $p.ExitCode; expired = $expired; closedByPlayer = $byPlayer; ended = (Get-Date -Format o) } | ConvertTo-Json | Set-Content (Join-Path $run 'result.json')
    "Game ended (expired=$expired, exit=$($p.ExitCode))."
} finally {
    foreach ($l in $locks) { $l.Dispose() }
    $after = @(Get-ChildItem -LiteralPath $source -File -Recurse | Select-Object FullName,Length,LastWriteTimeUtc)
    $diff = @(Compare-Object $before $after -Property FullName,Length,LastWriteTimeUtc)
    @{ files = $before.Count; unchanged = ($diff.Count -eq 0) } | ConvertTo-Json | Set-Content (Join-Path $run 'source-check.json')
    "Original game files unchanged: $($diff.Count -eq 0). Run folder: $run"
}
