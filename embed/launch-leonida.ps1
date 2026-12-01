# Runs a Leonida-family build (github.com/ProjectLeonida/mandy and its forks: the D3D12 runtime leonida.exe in
# d3d12\, started by the repo's own scripts\play-d3d12.ps1) for Project MK Launcher, with the game files
# read-locked and checked afterwards, like launch-victorynvidia.ps1 does for VIctory builds.
#   -Base  the build's folder (data, cache, runs)     -Repo  its code (the clone)
# The launcher's SETTINGS (%LOCALAPPDATA%\victory\victory-settings.txt) become the repo script's switches:
#   console Series S/X, DLSS off, frame generation (DLSS on RTX 40/50, FSR 3 on other cards), full screen.
# Everything else is the build's own: its F1 menu in the game (d3d12\leonida-settings.txt) keeps its choices.
param([int]$Seconds = 0, [string]$Base = $PSScriptRoot, [string]$Repo = '', [switch]$Warm, [switch]$PreloadFirst, [string]$Extra = '')
$ErrorActionPreference = 'Stop'
$base = $Base
$repo = if ($Repo) { $Repo } else { Join-Path $base 'src' }
$play = Join-Path $repo 'scripts\play-d3d12.ps1'
$exe = Join-Path $repo 'd3d12\target\diag\leonida.exe'
if (-not (Test-Path -LiteralPath $play)) { throw "Not a Leonida build (no scripts\play-d3d12.ps1): $repo" }
if (-not (Test-Path -LiteralPath $exe)) { throw "This build is not built yet: press REBUILD on its card. ($exe)" }
$gameFolderFile = Join-Path $env:LOCALAPPDATA 'ProjectMK\game-folder.txt'
$source = if (Test-Path $gameFolderFile) { (Get-Content $gameFolderFile -Raw).Trim().TrimStart([char]0xFEFF) } else { '' }
if (-not $source -or -not (Test-Path -LiteralPath $source)) { throw 'No game folder chosen yet: pick it in Project MK Launcher (BUILDS > GAME FOLDER).' }
$stamp = Get-Date -Format yyyyMMdd-HHmmss
$run = Join-Path $base "runs\run-$stamp"
New-Item -ItemType Directory -Force $run, (Join-Path $base 'data') | Out-Null

# Each Windows user has their own saves (data\users\<user>); the shader cache is shared (data\cache-2).
$userName = $env:USERNAME -replace '[^\w.-]', '_'
if (-not $userName) { $userName = 'default' }
$saves = Join-Path $base "data\users\$userName"
if (-not (Test-Path -LiteralPath $saves)) {
    New-Item -ItemType Directory -Force $saves | Out-Null
    # the first time: a copy of the shared saves when there are some (data\data, from ADD A BUILD)
    $shared = Join-Path $base 'data\data'
    if (Test-Path -LiteralPath $shared) { Copy-Item -Path (Join-Path ([Management.Automation.WildcardPattern]::Escape($shared)) '*') -Destination $saves -Recurse -Force }
}

# The launcher's choices
$menuFile = Join-Path $env:LOCALAPPDATA 'victory\victory-settings.txt'
$menu = @{}
if (Test-Path -LiteralPath $menuFile) { foreach ($l in Get-Content -LiteralPath $menuFile) { if ($l -match '^\s*([A-Z0-9_]+)\s*=(.*)$') { $menu[$Matches[1]] = $Matches[2].Trim() } } }
$a = @{ Game = $source; Data = (Join-Path $base 'data') }
# The log: warnings, plus the lines the launcher reads (fps once a second, FSR 3's counts, frame times, the
# window closing). Everything at info is hundreds of KB a second and buries the fps line.
$more = @{ LEONIDA_DATA_DIR = $saves; LEONIDA_LOG = 'warn,leonida_gpu::host=info,leonida_gpu::fsr=info,leonida_gpu::frame_times=info,leonida_hle::modules::lifecycle=info' }
$console = if ($menu['VICTORY_MENU_CONSOLE'] -eq 'series-x') { 'series-x' } else { 'series-s' }
if ($console -eq 'series-s') { $a.SeriesS = $true }
$dlss = "$($menu['VICTORY_MENU_DLSS'])"
if ($dlss -eq 'off') { $a.NoDlss = $true }
$fg = 0; if ("$($menu['VICTORY_MENU_FRAMEGEN'])" -match '^[1-6]$') { $fg = [math]::Max(2, [int]$menu['VICTORY_MENU_FRAMEGEN']) }
$gpu = (Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | Where-Object Name -match 'NVIDIA' | Select-Object -First 1).Name
$fgKind = 'off'
if ($fg -ge 2 -and $gpu -match 'RTX\s*(40|50)\d\d' -and $dlss -ne 'off') { $a.FrameGen = $fg; $fgKind = 'dlss' }
elseif ($fg -ge 2) {
    # FSR 3 frame generation on cards without DLSS frame generation: AMD's two signed DLLs, the build's own
    # (d3d12\amd-sdk\FidelityFX\bin) or the launcher's shared copy (<root>\amd-fidelityfx)
    $roots = @()
    $homeFile = Join-Path $env:LOCALAPPDATA 'ProjectMK\launcher-home.txt'
    if (Test-Path $homeFile) { $roots += (Get-Content $homeFile -Raw).Trim().TrimStart([char]0xFEFF) }
    $inst = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\ProjectMKLauncher' -ErrorAction SilentlyContinue).InstallLocation
    if ($inst) { $roots += $inst }
    if ((Split-Path $PSScriptRoot -Leaf) -eq 'work') { $roots += Split-Path $PSScriptRoot -Parent }
    $try = @((Join-Path $repo 'd3d12\amd-sdk\FidelityFX\bin')) + ($roots | Where-Object { $_ } | Select-Object -Unique | ForEach-Object { Join-Path $_ 'amd-fidelityfx' })
    $fsr = $try | Where-Object { Test-Path -LiteralPath (Join-Path $_ 'amd_fidelityfx_framegeneration_dx12.dll') } | Select-Object -First 1
    if ($fsr) { $a.FsrFrameGen = $true; $env:LEONIDA_FIDELITYFX_DIR = $fsr; $fgKind = 'fsr' }
    else { "FSR 3 frame generation was chosen, but AMD's files were not found (looked in: $($try -join '; '))." }
} else { $a.NoFrameGen = $true }
if ($menu['VICTORY_DISPLAY'] -eq 'fullscreen' -or $menu['VICTORY_FULLSCREEN'] -eq '1') { $a.Fullscreen = $true }
# SETTINGS > DISPLAY: the game's ray tracing (ON or ON RT CORES: this build has one way) and its motion blur
if ($menu['VICTORY_BVH_BUILDER'] -eq '1' -or $menu['VICTORY_HW_RT'] -eq '1') { $a.RayTracing = $true }
if ($menu['VICTORY_MENU_MOTION_BLUR'] -eq '1') { $a.MotionBlur = $true }
foreach ($kv in ($Extra -split ',' | Where-Object { $_ })) { if ($kv -match '^(LEONIDA_[A-Z0-9_]+)=(.*)$') { $more[$Matches[1]] = $Matches[2] } }
$a.More = $more
# For the launcher's overlay and cards (the names it reads from VIctory builds' runs)
@{
    LEONIDA_DATA_DIR = $saves; VICTORY_MENU_CONSOLE = $console
    VICTORY_DLSS = $(if ($dlss -ne 'off') { '1' } else { '0' }); VICTORY_DLSS_MODE = $(if ($console -eq 'series-s') { 'performance' } else { $dlss })
    VICTORY_FRAMEGEN = $(if ($fgKind -eq 'dlss') { '1' } else { '' }); VICTORY_FRAMEGEN_X = $(if ($fgKind -eq 'dlss') { "$fg" } else { '' })
    VICTORY_FSR_FRAMEGEN = $(if ($fgKind -eq 'fsr') { '1' } else { '' })
    switches = (($a.Keys | Where-Object { $_ -ne 'More' -and $_ -ne 'Game' -and $_ -ne 'Data' } | ForEach-Object { "-$_" }) -join ' ')
} | ConvertTo-Json | Set-Content (Join-Path $run 'settings.json')

# The original game files are read-locked while the build runs (it may read them, never write them).
$before = @(Get-ChildItem -LiteralPath $source -File -Recurse | Select-Object FullName,Length,LastWriteTimeUtc)
$locks = [System.Collections.Generic.List[System.IDisposable]]::new()
try {
    foreach ($f in $before) { $locks.Add([System.IO.File]::Open($f.FullName, 'Open', 'Read', 'Read')) }
    "Holding read locks on $($locks.Count) original game files."
    if ($Warm) {
        # PRELOAD: the build translates every shader and makes the pipelines earlier runs drew with by itself at each
        # start, so a preload is a start without the game: nothing else to do here.
        Set-Content -LiteralPath (Join-Path $run 'warm-shaders.log') 'This build prepares its shaders itself at every start.'
        Set-Content -LiteralPath (Join-Path $base 'preload-state.txt') "none|$((Get-Item -LiteralPath $exe).LastWriteTimeUtc.Ticks)||prepares its shaders at every start|$(Get-Date -Format o)|none"
        return
    }
    "Starting $repo with: $(($a.Keys | Where-Object { $_ -ne 'More' } | ForEach-Object { "-$_" }) -join ' ')"
    $start = Get-Date
    $ErrorActionPreference = 'Continue'
    # The repo's own start script (builds nothing: the launcher built it; translates shaders, then runs the game).
    # It starts leonida.exe with Start-Process -NoNewWindow, which writes to the console it inherits, not to a
    # pipeline: so it runs in a PowerShell of its own whose output goes to the run folder's files.
    $q = { param($v) "'" + ("$v" -replace "'", "''") + "'" }
    $line = "& $(& $q $play)"
    foreach ($k in $a.Keys) {
        $v = $a[$k]
        if ($k -eq 'More') { $line += " -More @{ " + (($v.Keys | ForEach-Object { "$_ = $(& $q $v[$_])" }) -join '; ') + " }" }
        elseif ($v -is [bool]) { if ($v) { $line += " -$k" } }
        else { $line += " -$k $(& $q $v)" }
    }
    $starter = Join-Path $run 'start.ps1'
    Set-Content -LiteralPath $starter -Value "`$ErrorActionPreference = 'Continue'`r`n$line`r`nexit `$LASTEXITCODE" -Encoding utf8
    $p = Start-Process -FilePath powershell -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', ('"' + $starter + '"')) `
        -WindowStyle Hidden -RedirectStandardOutput (Join-Path $run 'stdout.log') -RedirectStandardError (Join-Path $run 'stderr.log') -PassThru
    $null = $p.Handle
    "Started (pid $($p.Id)) at $(Get-Date -Format T)."
    $p.WaitForExit()
    $code = $p.ExitCode
    $closing = Join-Path $env:LOCALAPPDATA 'ProjectMK\closing-game.txt'
    $byPlayer = (Test-Path -LiteralPath $closing) -and (Get-Item -LiteralPath $closing).LastWriteTime -gt $start
    if (Test-Path -LiteralPath $closing) { Remove-Item -LiteralPath $closing -Force -ErrorAction SilentlyContinue }
    @{ exitCode = $code; expired = $false; closedByPlayer = $byPlayer; ended = (Get-Date -Format o) } | ConvertTo-Json | Set-Content (Join-Path $run 'result.json')
    "Game ended (exit=$code)."
} finally {
    foreach ($l in $locks) { $l.Dispose() }
    $after = @(Get-ChildItem -LiteralPath $source -File -Recurse | Select-Object FullName,Length,LastWriteTimeUtc)
    $diff = @(Compare-Object $before $after -Property FullName,Length,LastWriteTimeUtc)
    @{ files = $before.Count; unchanged = ($diff.Count -eq 0) } | ConvertTo-Json | Set-Content (Join-Path $run 'source-check.json')
    "Original game files unchanged: $($diff.Count -eq 0). Run folder: $run"
}
