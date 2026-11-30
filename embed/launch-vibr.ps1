# Runs VI-BR-PORT (8 GB NVIDIA fork of VIctory) on the Series S profile with its README's
# measured settings, with the original game files read-locked and checked afterwards.
# Presses Enter through the start screens via VICTORY_KEYS_FILE (works without focus).
# -PressForSeconds: automatic Enter presses through the start screens (for unattended tests).
# Off by default: in game Enter jumps (2026-11-26).
# -Upstream: upstream scripts/play.ps1 of 2026-11-27 (release, Series S, 1080p, thin lists, PORT_CONSTANTS=0,
#            guard/journal ports, CARD_TOUCHED, COMPARE_EVERY=30, new ambient), plus our POOL_NO_ASSERT. Use instead of -Fast.
param([int]$Seconds = 900, [int]$PressForSeconds = 0, [int]$PressEvery = 8, [switch]$Fast, [switch]$Upstream, [string]$Cache = '', [string[]]$Extra = @(),[switch]$TextureCap, [switch]$NoGuard, [switch]$Ports, [switch]$Warm, [switch]$All, [switch]$TexStaging, [string]$Display = '', [switch]$MouseKeyboard)
# -Seconds 0 (or less): no time limit; the game runs until its window is closed.
$limit = if ($Seconds -le 0) { [double]::MaxValue } else { $Seconds }
$ErrorActionPreference = 'Stop'
$work = $PSScriptRoot
# Game folder chosen in Project MK Launcher (first start); read-only use.
$gameFolderFile = Join-Path $env:LOCALAPPDATA 'ProjectMK\game-folder.txt'
$source = if (Test-Path $gameFolderFile) { (Get-Content $gameFolderFile -Raw).Trim().TrimStart([char]0xFEFF) } else { '' }
if (-not $source -or -not (Test-Path -LiteralPath $source)) { throw 'No game folder chosen yet: pick it in Project MK Launcher (BUILDS > GAME FOLDER).' }
$game = Join-Path $source 'game_scarlett_master.exe'
$victory = Join-Path $work 'VI-BR-PORT\target\release\victory.exe'
$stamp = Get-Date -Format yyyyMMdd-HHmmss
$run = Join-Path $work "vibr-run-$stamp"
New-Item -ItemType Directory -Force $run | Out-Null
$root = Join-Path $work 'vibr-data'
# -Cache <folder name under work>: another shader/pipeline cache (a test build's own; saves stay in vibr-data\data).
$cacheDir = if ($Cache) { Join-Path $work $Cache } else { Join-Path $root 'cache' }
New-Item -ItemType Directory -Force $cacheDir | Out-Null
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
$dataDir = Get-UserData $root
$keys = Join-Path $run 'keys.txt'

$before = @(Get-ChildItem -LiteralPath $source -File -Recurse | Select-Object FullName,Length,LastWriteTimeUtc)
$locks = [System.Collections.Generic.List[System.IDisposable]]::new()
try {
    foreach ($f in $before) { $locks.Add([System.IO.File]::Open($f.FullName,'Open','Read','Read')) }
    "Holding read locks on $($locks.Count) original game files."

    Get-ChildItem Env:VICTORY_* | ForEach-Object { Remove-Item "Env:$($_.Name)" }
    $settings = @{
        VICTORY_CACHE_DIR = $cacheDir; VICTORY_DATA_DIR = $dataDir
        VICTORY_KEYS_FILE = $keys
        # play.ps1 base settings
        VICTORY_TEXTURE_NO_WAIT = '1'; VICTORY_RELAY = '2'; VICTORY_WIDE_BACK = '1'; VICTORY_CARD_REHASH_RUNS = '1'
        VICTORY_JOIN_COPIES = '1'; VICTORY_INDIRECT_WINDOW = '1'; VICTORY_RELAY_COPY = '1'; VICTORY_CARD_STEPS = '2'
        VICTORY_INDIRECT_BATCH = '2'; VICTORY_MAP_THREADS = '1'; VICTORY_TITLE_PRIORITIES = '0'; VICTORY_CARD_AWAKE = '1'
        VICTORY_SHOW_AFTER = '1'; VICTORY_D3D12_DRED = 'light'; VICTORY_SKIP_PIPELINES = 'none'
        # README's measured 8 GB settings (THIN=0 on NVIDIA)
        VICTORY_RT_MISS = '1'; VICTORY_THIN = '0'; VICTORY_DISPLAY_MODE = '1920x1080'
        VICTORY_PIPELINE_BOOK = '1'; VICTORY_MEMORY_CARD_MB = '1024'; VICTORY_UPSCALER = '6'
        RUST_LOG = 'info'
    }
    if ($Fast) {
        # From trustno1-coder/VIctory-NVIDIA's measured NVIDIA set (6 -> ~22 fps on an RTX 5070),
        # sized for an 8 GB card. THIN stays 0 (VI-BR-PORT: THIN=1 halves fps on NVIDIA).
        $settings.VICTORY_RENDER_SCALE = '0.5'         # world drawn at half width/height
        $settings.VICTORY_OWN_UPSCALER = '1'           # title's own temporal upscaler (needed below scale 1)
        $settings.VICTORY_CARD_BUFFERS_MB = '1024'     # memory compares on the card
        # VI-BR-PORT upstream play.ps1 (2026-11-26 17:11 UTC), measured on an 8 GB 4060 Ti:
        $settings.VICTORY_CARD_BUFFERS_MIN_KB = '64'   # the card searches buffer copies from 64 KB
        $settings.VICTORY_AMBIENT = 'constant:0.1'     # faint constant indirect light (no blotches)
        $settings.VICTORY_AMBIENT_AIR = '0.8'          # bound the air's light (less haze; upstream 19:11 UTC)
        $settings.VICTORY_CARD_AWAKE = '0'             # card not kept awake (upstream 18:42 UTC)
        $settings.VICTORY_SKIP_RT_SHADOW = '1'         # skip RT shadow passes that come out lit (glowing hair, sun patches)
        $settings.VICTORY_PORT_CONSTANTS = '1'         # renderer port 1, as upstream now plays it
        $settings.VICTORY_DYNAMIC_SLOTS = '524288'     # no skipped draws for want of descriptor slots
        # Not 10000 (VIctory-NVIDIA's value): with a pipeline backlog every frame stalled
        # up to that long (~350 ms frames, run 2026-11-26 13:41). 24 ms is mangrove's
        # measured value: draws whose pipeline is not ready are skipped briefly instead.
        $settings.VICTORY_PIPELINE_WAIT_MS = '24'
        # Pipeline builders stay at the lowest priority (the default): raising them starved
        # the title's own threads (card idle ~260 ms a frame, run 2026-11-26 13:44).
        # Ported fixes (built into this VI-BR-PORT tree):
        $settings.VICTORY_POOL_NO_ASSERT = '1'         # mangrove: no stop when a fixed pool fills (~8 min in)
        # mangrove's VICTORY_TEXTURE_GUARD=0 (fork issue #310) is NOT used: with it the
        # picture went almost all white (run 2026-11-26 12:24). -NoGuard turns it on.
        if ($NoGuard) { $settings.VICTORY_TEXTURE_GUARD = '0' }
        # Texture cap (neptune-dolberth) is built in but off: with it on, big
        # black blocks showed on textures (run 2026-11-26 11:49). -TextureCap turns it on.
        if ($TextureCap) {
            $settings.VICTORY_LEVELS_ON_DEMAND = '1'
            $settings.VICTORY_TEXTURE_MAX_DIM = '1024'
        }
    }
    if ($Upstream) {
        # edsuuu/VI-BR-PORT scripts/play.ps1 as of 2026-11-27 09:47 (f48b60bb), non-Safe, no ray tracing.
        $up = @{
            VICTORY_UPSCALER = '6'; VICTORY_MEMORY_CARD_MB = '1024'; VICTORY_DISPLAY_MODE = '1920x1080'
            VICTORY_PIPELINE_BOOK = '1'; VICTORY_NO_WATCHDOG = '1'; VICTORY_D3D12_DRED = 'light'; VICTORY_SKIP_PIPELINES = 'none'
            VICTORY_TEXTURE_NO_WAIT = '1'; VICTORY_RELAY = '2'; VICTORY_WIDE_BACK = '1'; VICTORY_CARD_REHASH_RUNS = '1'
            VICTORY_JOIN_COPIES = '1'; VICTORY_INDIRECT_WINDOW = '1'; VICTORY_RELAY_COPY = '1'; VICTORY_CARD_STEPS = '2'
            VICTORY_INDIRECT_BATCH = '2'; VICTORY_MAP_THREADS = '1'; VICTORY_TITLE_PRIORITIES = '0'; VICTORY_CARD_AWAKE = '0'
            VICTORY_SHOW_AFTER = '1'; VICTORY_CARD_BUFFERS_MIN_KB = '64'; VICTORY_PORT_CONSTANTS = '0'
            VICTORY_AMBIENT = 'constant:0.1:0.5'; VICTORY_AMBIENT_OUTSIDE = '1:0.16'
            VICTORY_AMBIENT_KEY = '0.2:8:room:air:geo'; VICTORY_AMBIENT_AIR = '0.8'
            VICTORY_THIN = '1'; VICTORY_JOIN_PARTS = '8'; VICTORY_UPLOAD_AHEAD = '1'
            VICTORY_PORT_GUARD = '1'; VICTORY_PORT_JOURNAL = '1'; VICTORY_CARD_TOUCHED = '1'; VICTORY_CARD_COMPARE_EVERY = '30'
            VICTORY_RT_MISS = '1'
            VICTORY_POOL_NO_ASSERT = '1'   # ours (mangrove): no stop when a fixed pool fills
            # play.ps1 base-set additions up to 29 Nov (origin/main 2063ca13): light estimate by day, contrast, scene cuts,
            # softer air and room edges; the paired wave form and early depth for the programs it names.
            VICTORY_AMBIENT_DAY = '0.5:2'; VICTORY_AMBIENT_CONTRAST = '4:8'; VICTORY_AMBIENT_CUT = '3'
            VICTORY_AMBIENT_AIR_SOFT = '1'; VICTORY_AMBIENT_EDGE = '4'
            VICTORY_WAVE_PAIRED_FOR = '5dc3b25986622949,6f225b641c5b0708,1aa247ed3653b616,a1bf269d5b19f025'
            VICTORY_EARLY_DEPTH_FOR = 'd16aa6328e7f5025'
        }
        foreach ($k in $up.Keys) { $settings[$k] = $up[$k] }
    }
    # Mouse and keyboard (upstream play.ps1 -MouseKeyboard, 28 Nov): keys and sensitivity in
    # %LOCALAPPDATA%ictoryindings.ini (shared with VIctory-NVIDIA); keyboard keys in the prompts come with it.
    # Off by default (made for controller play); -MouseKeyboard turns it on.
    if ($MouseKeyboard) {
        $bindings = Join-Path $env:LOCALAPPDATA 'victoryindings.ini'
        if (-not (Test-Path -LiteralPath $bindings)) {
            New-Item -ItemType Directory -Force (Split-Path $bindings) | Out-Null
            Copy-Item -LiteralPath (Join-Path $work 'VI-BR-PORTindings.ini') $bindings
        }
        $settings.VICTORY_MNK_BINDINGS = $bindings
    }
    # -Extra KEY=VALUE,...: one-off settings for A/B tests, applied over everything above.
    foreach ($kv in ($Extra -split ',' | Where-Object { $_ })) { if ($kv -match '^(VICTORY_[A-Z0-9_]+)=(.*)$') { $settings[$Matches[1]] = $Matches[2] } else { "ignored -Extra '$kv'" } }
    # Voltexs/VIctory-RTXNvidia: unpooled card textures (frees ~2.5 GB on 8 GB cards).
    if ($TexStaging) { $settings.VICTORY_TEXTURE_POOL = 'staging' }
    if ($Display -match '^\d+x\d+$') { $settings.VICTORY_DISPLAY_MODE = $Display }   # from the launcher's Settings
    if ($Ports) {
        # Belobug/VIctory-Belobug-AMD opt-ins that applied onto this tree (2026-11-26):
        $settings.VICTORY_PORT_CONSTANTS = '1'   # renderer port 1: title's 32-bit graphics heap used in place
        $settings.VICTORY_RESIDENCY = '1'        # residency budgets: back off when card/RAM memory runs low
    }
    foreach ($k in $settings.Keys) { Set-Item "Env:$k" $settings[$k] }
    $settings | ConvertTo-Json | Set-Content (Join-Path $run 'settings.json')
    if ($Warm) {
        # Precompile instead of playing: translate every shader of the D: copy of the
        # shader archive into the cache, then build the pipelines earlier runs used.
        $rpf = Join-Path $work 'game-inspection-20261124\shaders.rpf'
        $ErrorActionPreference = 'Continue'   # the tools log progress to stderr
        "Translating shaders from $rpf ..."
        & $victory shaders $rpf --jobs 10 2>&1 | ForEach-Object { "$_" } | Tee-Object (Join-Path $run 'warm-shaders.log') | Select-Object -Last 5
        if ($All) {
            "Building EVERY pipeline the title has created (about 89,000; an hour or more) ..."
            # --again: the tool's own "made before" list does not know the driver may have
            # dropped them (its cache was size-limited until 2026-11-26 13:50).
            & $victory warm --again --jobs 6 2>&1 | ForEach-Object { "$_" } | Tee-Object (Join-Path $run 'warm-pipelines.log') | Select-Object -Last 5
        } else {
            "Building pipelines earlier runs drew with ..."
            & $victory warm --used --jobs 6 2>&1 | ForEach-Object { "$_" } | Tee-Object (Join-Path $run 'warm-pipelines.log') | Select-Object -Last 5
        }
        "Warm-up done at $(Get-Date -Format T)."
        return
    }

    $p = Start-Process -FilePath $victory -WorkingDirectory (Join-Path $work 'VI-BR-PORT') `
        -ArgumentList @('run', ('"' + $game + '"'), '--console', 'series-s', '--execute') `
        -RedirectStandardOutput (Join-Path $run 'stdout.log') -RedirectStandardError (Join-Path $run 'stderr.log') -PassThru
    $null = $p.Handle   # kept open so the exit code can be read when it ends (else it reads empty)
    "Started pid $($p.Id) at $(Get-Date -Format T); limit $Seconds s. Pressing Enter every $PressEvery s for $PressForSeconds s."
    $start = Get-Date
    while (-not $p.HasExited -and ((Get-Date) - $start).TotalSeconds -lt $limit) {
        $t = ((Get-Date) - $start).TotalSeconds
        if ($t -ge 20 -and $t -lt $PressForSeconds -and -not (Test-Path $keys)) { Set-Content -LiteralPath $keys -Value 'Enter' -NoNewline }
        Start-Sleep -Seconds $PressEvery
    }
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
