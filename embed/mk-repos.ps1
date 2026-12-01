# Project MK Launcher: check, update and add game builds. Everything is built from source here.
#   -Check             fetch every build in launcher-repos.txt and count the new changes
#   -Update <name>     back up victory.exe, merge the new changes, rebuild (goes back if the build fails)
#   -Build <name>      rebuild only
#   -Add <github url>  download a VIctory fork's source, give it its own folder (with a copy of the saves), build it
#   -AddFromClipboard  the same with a link copied to the clipboard
#   -PickGame          ask for the game folder (first start) and save it for every build
#   -Setup             install what building needs and this PC lacks (Git, Rust, Visual Studio Build Tools) with winget
#   -SelfUpdate <exe> -WaitPid <pid>  replace the launcher with the newest release of its own GitHub repo, then start it
#   -Saves <name> -Do backup|restore|import   back up a build's saves (zip), put a backup back, or bring saves in from elsewhere
#   -Delete <name>     back up its saves, take it off the list and delete its folder (only folders the launcher made)
#   -PickBuildsFolder  ask where new builds go (saved per Windows user)
#   -Caps              look at what every build can do (from its own victory.exe --help and source): its preload
#                      command, DLSS support, and where its DLSS files are -> work\repo-status\<name>.caps.txt
#   -GetDlss           get NVIDIA's DLSS files once into <root>\nvidia-sdk, shared by every build (from another
#                      build that has them, else from NVIDIA's GitHub; kept only when signed by NVIDIA)
# Status per build: work\repo-status\<name>.txt = "state|new changes|head|note|pid"; logs in work\repo-logs.
# The launcher's own newest release: work\repo-status\_launcher.txt = "tag|exe download link" (written by -Check).
# New builds go in <root>\Repos\<owner>-<repo> (or the folder chosen with -PickBuildsFolder): src (the code) plus their own data, cache and runs.
# Save backups: <root>\backups\<build>\saves-<user>-<time>-<why>.zip (the newest 10 per build and user are kept).
# Never writes to the game folder. Game builds are built from source; the only exe downloaded is the launcher's own release.
param([switch]$Check, [string]$Update = '', [string]$Build = '', [string]$Add = '', [switch]$AddFromClipboard, [switch]$PickGame, [switch]$Setup,
      [string]$SelfUpdate = '', [int]$WaitPid = 0, [string]$Saves = '', [string]$Do = '', [string]$Delete = '', [switch]$PickBuildsFolder,
      [switch]$Caps, [switch]$GetDlss, [switch]$CheckLauncher)
$ErrorActionPreference = 'Continue'
$work = $PSScriptRoot
$config = Join-Path $work 'launcher-repos.txt'
$statusDir = Join-Path $work 'repo-status'
$logDir = Join-Path $work 'repo-logs'
$defaultRepos = Join-Path (Split-Path $work -Parent) 'Repos'
$reposRoot = $defaultRepos
# Where new builds go, if chosen (BUILDS FOLDER in the launcher's settings): per Windows user.
$buildsFolderFile = Join-Path $env:LOCALAPPDATA 'ProjectMK\builds-folder.txt'
if (Test-Path -LiteralPath $buildsFolderFile) {
    $chosen = ([IO.File]::ReadAllText($buildsFolderFile)).Trim([char]0xFEFF, ' ', "`r", "`n")
    if ($chosen -and (Test-Path -LiteralPath $chosen)) { $reposRoot = $chosen }
}
$backupRoot = Join-Path (Split-Path $work -Parent) 'backups'
$savesFile = Join-Path $statusDir '_saves.txt'
$addFile = Join-Path $statusDir '_add.txt'
$gameFile = Join-Path $env:LOCALAPPDATA 'ProjectMK\game-folder.txt'
foreach ($d in $statusDir, $logDir, $reposRoot) { [void][IO.Directory]::CreateDirectory($d) }
$git = 'git'
# Never wait for a login nobody can see (the window is hidden): a private or deleted repo fails at once.
$env:GIT_TERMINAL_PROMPT = '0'
$env:GCM_INTERACTIVE = 'never'
$gitQuiet = @('-c', 'credential.helper=', '-c', 'core.askPass=')
$script:noRust = $false
$needRust = 'needs Rust (rustup.rs) and Visual Studio Build Tools to build'

# Text files the launcher reads are written without a byte order mark.
function Write-Text($path, $text) { [IO.File]::WriteAllText($path, $text, (New-Object Text.UTF8Encoding $false)) }

# Tools installed since the launcher started are on the saved PATH, not on the one it handed down.
$env:PATH = (@([Environment]::GetEnvironmentVariable('Path', 'Machine'), [Environment]::GetEnvironmentVariable('Path', 'User'),
    (Join-Path $env:USERPROFILE '.cargo\bin'), (Join-Path $env:ProgramFiles 'Git\cmd'), $env:PATH) | Where-Object { $_ }) -join ';'

# What building needs that this PC lacks (a toolchain kept in work\ counts as having it).
function Get-MissingTools {
    $miss = @()
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) { $miss += 'git' }
    if (-not (Test-Path -LiteralPath (Join-Path $work 'victory-env\cargo\bin\cargo.exe')) -and -not (Get-Command cargo -ErrorAction SilentlyContinue)) { $miss += 'rust' }
    $vc = @(${env:ProgramFiles(x86)}, $env:ProgramFiles) | Where-Object { $_ } | ForEach-Object {
        Get-ChildItem -Path (Join-Path $_ 'Microsoft Visual Studio\*\*\VC\Tools\MSVC') -Directory -ErrorAction SilentlyContinue }
    if (-not (Test-Path -LiteralPath (Join-Path $work 'toolchain\msvc')) -and -not $vc) { $miss += 'buildtools' }
    $miss
}

# The launcher's own releases (a public repo: no login needed).
$launcherRepo = 'MKonline08/project-mk-launcher'
$launcherFile = Join-Path $statusDir '_launcher.txt'
function Get-LauncherRelease {
    try {
        $rel = Invoke-RestMethod -Uri "https://api.github.com/repos/$launcherRepo/releases/latest" -Headers @{ 'User-Agent' = 'project-mk-launcher' } -TimeoutSec 15
        # the launcher itself, not the setup (Project-MK-Setup.exe) that comes with it
        $asset = @($rel.assets | Where-Object { $_.name -eq 'Project-MK-Launcher.exe' }) + @($rel.assets | Where-Object { $_.name -like '*.exe' -and $_.name -notlike '*Setup*' }) | Select-Object -First 1
        if ($rel.tag_name -and $asset) { Write-Text $launcherFile "$($rel.tag_name)|$($asset.browser_download_url)" }
        # the launcher's PATCH NOTES: the newest releases' notes, newest first ("## 1.6.0" then its lines)
        $all = Invoke-RestMethod -Uri "https://api.github.com/repos/$launcherRepo/releases?per_page=10" -Headers @{ 'User-Agent' = 'project-mk-launcher' } -TimeoutSec 15
        $notes = foreach ($r in $all) { if (-not $r.draft) { "## $($r.tag_name)"; "$($r.body)" } }
        Write-Text (Join-Path $statusDir '_launcher-notes.txt') (($notes -join "`n") + "`n")
    } catch { }
}

if ($SelfUpdate) {
    # Download first; the old exe is only replaced by a whole, real Windows program from the launcher's own repo.
    $ok = $false
    $new = "$SelfUpdate.new"
    try {
        $url = ([IO.File]::ReadAllText($launcherFile)).Trim().Split('|')[1]
        if ($url -match ('^https://github\.com/' + [regex]::Escape($launcherRepo) + '/releases/download/')) {
            $ProgressPreference = 'SilentlyContinue'
            Invoke-WebRequest -Uri $url -OutFile $new -UseBasicParsing -TimeoutSec 300 -Headers @{ 'User-Agent' = 'project-mk-launcher' }
            $head = [byte[]]::new(2)
            $fs = [IO.File]::OpenRead($new); [void]$fs.Read($head, 0, 2); $len = $fs.Length; $fs.Dispose()
            $ok = $head[0] -eq 0x4D -and $head[1] -eq 0x5A -and $len -gt 500KB
        }
    } catch { $ok = $false }
    if ($WaitPid) { try { Wait-Process -Id $WaitPid -Timeout 30 -ErrorAction Stop } catch { } }
    if ($ok) {
        try {
            $old = "$SelfUpdate.old"
            Remove-Item -LiteralPath $old -Force -ErrorAction SilentlyContinue
            Move-Item -LiteralPath $SelfUpdate -Destination $old -Force -ErrorAction Stop
            Move-Item -LiteralPath $new -Destination $SelfUpdate -Force -ErrorAction Stop
        } catch {
            # put the old one back if the swap went half way
            if (-not (Test-Path -LiteralPath $SelfUpdate) -and (Test-Path -LiteralPath "$SelfUpdate.old")) { Move-Item -LiteralPath "$SelfUpdate.old" -Destination $SelfUpdate -Force }
        }
    }
    Remove-Item -LiteralPath $new -Force -ErrorAction SilentlyContinue
    Start-Process -FilePath $SelfUpdate -WorkingDirectory (Split-Path $SelfUpdate -Parent)
    exit 0
}

if ($Setup) {
    $host.UI.RawUI.WindowTitle = 'Project MK: installing build tools'
    $miss = @(Get-MissingTools)
    if (-not $miss) { Write-Host 'This PC already has everything building needs.'; Start-Sleep 4; exit 0 }
    if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
        Write-Host 'winget is missing. Install "App Installer" from the Microsoft Store, then press INSTALL TOOLS again.'
        Read-Host 'Press Enter to close'; exit 1
    }
    $pkgs = @{
        git        = @('Git.Git', @())
        rust       = @('Rustlang.Rustup', @())
        buildtools = @('Microsoft.VisualStudio.2022.BuildTools', @('--override', '--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'))
    }
    Write-Host "Installing: $($miss -join ', '). This can take 10 to 30 minutes; Windows may ask for admin."
    foreach ($m in $miss) {
        $id, $more = $pkgs[$m]
        Write-Host ''
        Write-Host "=== $id"
        winget install --id $id --exact --silent --accept-source-agreements --accept-package-agreements @more
    }
    $env:PATH = (@([Environment]::GetEnvironmentVariable('Path', 'Machine'), [Environment]::GetEnvironmentVariable('Path', 'User'), (Join-Path $env:USERPROFILE '.cargo\bin'), $env:PATH) | Where-Object { $_ }) -join ';'
    if ('rust' -in $miss -and (Get-Command rustup -ErrorAction SilentlyContinue)) { rustup default stable-x86_64-pc-windows-msvc }
    $left = @(Get-MissingTools)
    Write-Host ''
    if ($left) { Write-Host "Still missing: $($left -join ', '). Restart the PC and press INSTALL TOOLS again." }
    else { Write-Host 'Done. Go back to the launcher and add a build.' }
    Read-Host 'Press Enter to close'
    exit 0
}

if ($PickGame) {
    Add-Type -AssemblyName System.Windows.Forms
    $owner = New-Object System.Windows.Forms.Form -Property @{ TopMost = $true }
    $dlg = New-Object System.Windows.Forms.FolderBrowserDialog
    $dlg.Description = 'Pick the folder that has game_scarlett_master.exe in it. Nothing in it is changed.'
    $dlg.ShowNewFolderButton = $false
    while ($true) {
        if ($dlg.ShowDialog($owner) -ne 'OK') { exit 1 }
        if (Test-Path -LiteralPath (Join-Path $dlg.SelectedPath 'game_scarlett_master.exe')) { break }
        [System.Windows.Forms.MessageBox]::Show($owner, "That folder has no game_scarlett_master.exe. Pick the game's main folder.", 'Project MK') | Out-Null
    }
    [void][IO.Directory]::CreateDirectory((Split-Path $gameFile -Parent))
    Write-Text $gameFile $dlg.SelectedPath
    exit 0
}
if ($PickBuildsFolder) {
    Add-Type -AssemblyName System.Windows.Forms
    $owner = New-Object System.Windows.Forms.Form -Property @{ TopMost = $true }
    $dlg = New-Object System.Windows.Forms.FolderBrowserDialog
    $dlg.Description = 'Pick where new builds go (about 10 GB each). Builds already added stay where they are.'
    $dlg.ShowNewFolderButton = $true
    if ($dlg.ShowDialog($owner) -ne 'OK') { exit 1 }
    [void][IO.Directory]::CreateDirectory((Split-Path $buildsFolderFile -Parent))
    Write-Text $buildsFolderFile $dlg.SelectedPath
    exit 0
}
if ($AddFromClipboard) { $Add = (Get-Clipboard -Raw); if (-not $Add) { $Add = 'none' } }

if (-not (Test-Path -LiteralPath $config)) {
    $rows = @('# name|repo folder|update from|kind|data folder (kind: vibr, nvidia, fork or leonida)')
    $vibr = Join-Path $work 'VI-BR-PORT'
    if (Test-Path -LiteralPath (Join-Path $vibr '.git')) { $rows += "VI-BR-PORT|$vibr|origin/main|vibr|" }
    foreach ($nvb in @((Join-Path $reposRoot 'VICTORY-NVIDIA'), 'D:\VictoryNvidia-Source', 'C:\VictoryNvidia-Source')) {
        if (Test-Path -LiteralPath (Join-Path $nvb 'VIctory-NVIDIA\.git')) { $rows += "VICTORY-NVIDIA|$nvb\VIctory-NVIDIA|origin/main|nvidia|$nvb"; break }
    }
    Write-Text $config (($rows -join "`r`n") + "`r`n")
}
function Get-Repos {
    [IO.File]::ReadAllLines($config) | Where-Object { $_ -and -not $_.StartsWith('#') -and $_.Contains('|') } | ForEach-Object {
        $f = $_.Split('|')
        [pscustomobject]@{ Name = $f[0]; Dir = $f[1]; Ref = $f[2]; Kind = $f[3]; Base = $(if ($f.Count -gt 4) { $f[4] } else { '' }) }
    }
}
function Get-State($name) {
    $p = Join-Path $statusDir "$name.txt"
    if (-not (Test-Path -LiteralPath $p)) { return $null }
    $f = [IO.File]::ReadAllText($p).Split('|')
    $alive = $false
    if ($f.Count -gt 4 -and $f[4] -match '^\d+$') { $alive = [bool](Get-Process -Id ([int]$f[4]) -ErrorAction SilentlyContinue) }
    [pscustomobject]@{ State = $f[0]; Busy = ($f[0] -in 'CHECKING', 'UPDATING', 'BUILDING', 'ADDING', 'DELETING') -and $alive }
}
$script:busy = $null
function Set-State($name, $state, $count, $note) {
    $r = Get-Repos | Where-Object Name -eq $name
    $head = if ($r -and (Test-Path -LiteralPath (Join-Path $r.Dir '.git'))) { (& $git -C $r.Dir rev-parse --short HEAD 2>$null) } else { '' }
    $note = ($note -replace '[|\r\n]', ' ')
    $dst = Join-Path $statusDir "$name.txt"
    $tmp = Join-Path $statusDir "$name.$PID.tmp"
    Write-Text $tmp "$state|$count|$head|$note|$PID"
    if (Test-Path -LiteralPath $dst) { [IO.File]::Replace($tmp, $dst, [NullString]::Value) } else { [IO.File]::Move($tmp, $dst) }
    $script:busy = if ($state -in 'CHECKING', 'UPDATING', 'BUILDING', 'ADDING', 'DELETING') { $name } else { $null }
}
function Get-NewCount($r) {
    $n = & $git -C $r.Dir rev-list --count "HEAD..$($r.Ref)" 2>$null
    if ($LASTEXITCODE -ne 0) { return -1 }
    [int]$n
}
# The game's exe: VIctory builds' target\release\victory.exe, Leonida builds' d3d12\target\diag\leonida.exe.
function Get-GameExe($r) { if ($r.Kind -eq 'leonida') { Join-Path $r.Dir 'd3d12\target\diag\leonida.exe' } else { Join-Path $r.Dir 'target\release\victory.exe' } }
function Test-GameRunning($r) {
    $dir = $r.Dir.TrimEnd('\').ToLower() + '\'
    # A game started as administrator hides its path: count it as running to be safe.
    [bool](Get-Process victory, leonida, leonida_sm -ErrorAction SilentlyContinue | Where-Object { -not $_.Path -or $_.Path.ToLower().StartsWith($dir) })
}
function Use-Toolchain($tmp) {
    $tc = Join-Path $work 'toolchain'
    $msvc = Join-Path $tc 'msvc'
    [void][IO.Directory]::CreateDirectory($tmp)
    $env:TEMP = $env:TMP = $tmp
    if (-not (Test-Path -LiteralPath (Join-Path $work 'victory-env\cargo\bin\cargo.exe'))) {
        # No toolchain kept next to the launcher: the PC's own Rust (rustup.rs) and Visual Studio Build Tools.
        return [bool](Get-Command cargo -ErrorAction SilentlyContinue)
    }
    if (-not (Test-Path -LiteralPath $msvc)) { return $true }
    $vc = Get-ChildItem -LiteralPath (Join-Path $msvc 'VC/Tools/MSVC') -Directory | Sort-Object Name -Descending | Select-Object -First 1
    $sdkRoot = Join-Path $msvc 'Windows Kits/10'
    $sdk = Get-ChildItem -LiteralPath (Join-Path $sdkRoot 'Lib') -Directory | Sort-Object Name -Descending | Select-Object -First 1
    $env:PATH = "$(Join-Path $vc.FullName 'bin/Hostx64/x64');$(Join-Path $sdkRoot ('bin/' + $sdk.Name + '/x64'));$(Join-Path $work 'python');$(Join-Path $tc 'llvm/Library/bin');$env:PATH"
    $inc = @((Join-Path $vc.FullName 'include')) + (@('ucrt', 'shared', 'um', 'winrt', 'cppwinrt') | ForEach-Object { Join-Path $sdkRoot ('Include/' + $sdk.Name + '/' + $_) })
    $env:INCLUDE = $inc -join ';'
    $lib = @((Join-Path $vc.FullName 'lib/x64')) + (@('ucrt', 'um') | ForEach-Object { Join-Path $sdkRoot ('Lib/' + $sdk.Name + '/' + $_ + '/x64') })
    $env:LIB = $lib -join ';'
    $env:WindowsSdkDir = $sdkRoot + '\'
    $env:WindowsSDKVersion = $sdk.Name + '\'
    $env:WindowsSDKLibVersion = $sdk.Name + '\'
    $env:VULKAN_SDK = Join-Path $tc 'vulkan-headers'
    $ve = Join-Path $work 'victory-env'
    $env:CARGO_HOME = "$ve/cargo"
    $env:RUSTUP_HOME = "$ve/rustup"
    $env:PATH = "$ve/cargo/bin;$env:PATH"
    $env:RUSTUP_TOOLCHAIN = '1.98.1-x86_64-pc-windows-msvc'
    $true
}
function Invoke-Build($r, $log) {
    Set-State $r.Name 'BUILDING' 0 'building from source, 10 to 20 minutes'
    if (-not (Use-Toolchain (Join-Path (Split-Path $r.Dir -Parent) 'tmp'))) {
        "=== no Rust found: install it from https://rustup.rs and Visual Studio Build Tools (C++)" | Add-Content -LiteralPath $log
        $script:noRust = $true
        return $false
    }
    if ($r.Kind -eq 'leonida') {
        # Leonida builds: the repo's own build script (d3d12\scripts\build-nvidia.ps1: the diag profile, with DLSS when
        # NVIDIA's SDK files are in d3d12\nvidia-sdk), with the toolchain set up above.
        "=== d3d12\scripts\build-nvidia.ps1  $(Get-Date)" | Add-Content -LiteralPath $log
        $ErrorActionPreference = 'Continue'
        & (Join-Path $r.Dir 'd3d12\scripts\build-nvidia.ps1') *>&1 | ForEach-Object { "$_" } | Add-Content -LiteralPath $log
        return (Test-Path -LiteralPath (Get-GameExe $r)) -and $LASTEXITCODE -eq 0
    }
    Push-Location -LiteralPath $r.Dir
    "=== cargo build --release --locked -p victory  $(Get-Date)" | Add-Content -LiteralPath $log
    cargo build --release --locked -p victory 2>&1 | ForEach-Object { "$_" } | Add-Content -LiteralPath $log
    if ($LASTEXITCODE -ne 0) {
        # A fork whose Cargo.lock is behind: build without --locked (crates come from crates.io, still source).
        "=== retry without --locked" | Add-Content -LiteralPath $log
        cargo build --release -p victory 2>&1 | ForEach-Object { "$_" } | Add-Content -LiteralPath $log
    }
    $ok = $LASTEXITCODE -eq 0
    Pop-Location
    $ok
}
# VI-BR-PORT: a new translator needs its own shader cache, seeded from the current one.
function New-VibrCache($r) {
    $file = Join-Path $work 'vibr-cache.txt'
    $old = if (Test-Path -LiteralPath $file) { [IO.File]::ReadAllText($file).Trim([char]0xFEFF, ' ', "`r", "`n") } else { 'vibr-cache-1129' }
    $new = 'vibr-cache-' + (& $git -C $r.Dir rev-parse --short HEAD)
    $src = Join-Path $work $old
    $dst = Join-Path $work $new
    [void][IO.Directory]::CreateDirectory($dst)
    foreach ($f in 'known-pipelines.bin', 'known-shaders.bin', 'early-pipelines.txt') {
        $p = Get-ChildItem -LiteralPath $src -Recurse -Filter $f -ErrorAction SilentlyContinue | Select-Object -First 1
        if ($p) {
            $to = Join-Path $dst ($p.FullName.Substring($src.Length).TrimStart('\'))
            [void][IO.Directory]::CreateDirectory((Split-Path $to -Parent))
            Copy-Item -Force -LiteralPath $p.FullName -Destination $to
        }
    }
    Write-Text $file $new
}

# ---- saves: each Windows user's are in <data>\users\<user> (VI-BR-PORT: work\vibr-data, others: <base>\data)
$userName = $env:USERNAME -replace '[^\w.-]', '_'
if (-not $userName) { $userName = 'default' }
function Get-DataRoot($r) { if ($r.Kind -eq 'vibr') { Join-Path $work 'vibr-data' } elseif ($r.Base) { Join-Path $r.Base 'data' } else { '' } }
function Get-UserSaves($r) { $d = Get-DataRoot $r; if ($d) { Join-Path $d "users\$userName" } else { '' } }
function Get-BackupDir($r) { Join-Path $backupRoot ($r.Name -replace '[^\w.-]', '_') }
function Set-Saves($state, $msg) { Write-Text $savesFile "$state|$($msg -replace '[|\r\n]', ' ')|$(Get-Date -Format 'HH:mm')" }
# Zips this user's saves of a build (temp files and crash logs left out); keeps the newest 10.
function Backup-Saves($r, $why) {
    $src = Get-UserSaves $r
    if (-not $src -or -not (Test-Path -LiteralPath $src)) { return $null }
    $files = @(Get-ChildItem -LiteralPath $src -File -Recurse -ErrorAction SilentlyContinue | Where-Object {
        $rel = $_.FullName.Substring($src.Length).TrimStart('\'); $rel -notmatch '(^|\\)temp(\\|$)' -and $_.Name -ne 'crashes.log' })
    if (-not $files) { return $null }
    $dir = Get-BackupDir $r
    [void][IO.Directory]::CreateDirectory($dir)
    $zip = Join-Path $dir ("saves-$userName-" + (Get-Date -Format yyyyMMdd-HHmmss) + "-$why.zip")
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $z = [IO.Compression.ZipFile]::Open($zip, 'Create')
    try {
        foreach ($f in $files) {
            $rel = $f.FullName.Substring($src.Length).TrimStart('\').Replace('\', '/')
            [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($z, $f.FullName, $rel)
        }
    } finally { $z.Dispose() }
    Get-ChildItem -LiteralPath $dir -Filter "saves-$userName-*.zip" | Sort-Object Name -Descending | Select-Object -Skip 10 | Remove-Item -Force -ErrorAction SilentlyContinue
    $zip
}
# A list to pick one line from (big enough to read); the index picked, or -1.
function Show-Choice($title, $prompt, [string[]]$items) {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $f = New-Object System.Windows.Forms.Form -Property @{ Text = $title; Width = 720; Height = 460; TopMost = $true; StartPosition = 'CenterScreen'; FormBorderStyle = 'FixedDialog'; MaximizeBox = $false; MinimizeBox = $false }
    $f.Font = New-Object System.Drawing.Font('Segoe UI', 11)
    $l = New-Object System.Windows.Forms.Label -Property @{ Text = $prompt; Left = 16; Top = 12; Width = 670; Height = 48 }
    $lb = New-Object System.Windows.Forms.ListBox -Property @{ Left = 16; Top = 64; Width = 670; Height = 280 }
    foreach ($i in $items) { [void]$lb.Items.Add($i) }
    if ($items.Count) { $lb.SelectedIndex = 0 }
    $ok = New-Object System.Windows.Forms.Button -Property @{ Text = 'OK'; Left = 470; Top = 360; Width = 100; Height = 34; DialogResult = 'OK' }
    $no = New-Object System.Windows.Forms.Button -Property @{ Text = 'Cancel'; Left = 586; Top = 360; Width = 100; Height = 34; DialogResult = 'Cancel' }
    $lb.Add_DoubleClick({ $f.DialogResult = 'OK'; $f.Close() })
    $f.Controls.AddRange(@($l, $lb, $ok, $no)); $f.AcceptButton = $ok; $f.CancelButton = $no
    if ($f.ShowDialog() -eq 'OK') { $lb.SelectedIndex } else { -1 }
}
# A folder that holds saves, in any of the usual shapes, as "title folders": a data folder (with
# 7952987A\saves in it), one title folder (with saves in it), or the saves folder itself.
function Get-TitleDirs($path) {
    if (Get-ChildItem -LiteralPath $path -Directory -ErrorAction SilentlyContinue | Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'saves') }) {
        return @(Get-ChildItem -LiteralPath $path -Directory | Where-Object { Test-Path -LiteralPath (Join-Path $_.FullName 'saves') } | ForEach-Object { @{ Dir = $_.FullName; Id = $_.Name } })
    }
    $leaf = Split-Path $path -Leaf
    if (Test-Path -LiteralPath (Join-Path $path 'saves')) { return @(@{ Dir = $path; Id = $(if ($leaf -match '^[0-9A-Fa-f]{8}$') { $leaf } else { '7952987A' }) }) }
    if ($leaf -eq 'saves') { $p = Split-Path $path -Parent; $pl = Split-Path $p -Leaf; return @(@{ Dir = $p; Id = $(if ($pl -match '^[0-9A-Fa-f]{8}$') { $pl } else { '7952987A' }) }) }
    @()
}
# Puts saves (and their game settings) from title folders into this user's saves of a build.
function Copy-SavesIn($r, $titles) {
    $dst = Get-UserSaves $r
    foreach ($t in $titles) {
        foreach ($sub in 'saves', 'storage') {
            $from = Join-Path $t.Dir $sub
            if (-not (Test-Path -LiteralPath $from)) { continue }
            $to = Join-Path $dst "$($t.Id)\$sub"
            if (Test-Path -LiteralPath $to) { Remove-Item -LiteralPath $to -Recurse -Force }
            [void][IO.Directory]::CreateDirectory($to)
            Copy-Item -Recurse -Force -Path (Join-Path ([Management.Automation.WildcardPattern]::Escape($from)) '*') -Destination $to
        }
    }
}
# Folders the launcher made itself (only those are ever deleted).
function Test-OwnFolder($path) {
    if (-not $path) { return $false }
    try { $p = [IO.Path]::GetFullPath($path).TrimEnd('\').ToLower() + '\' } catch { return $false }
    foreach ($root in @($defaultRepos, $reposRoot) | Select-Object -Unique) {
        $rr = [IO.Path]::GetFullPath($root).TrimEnd('\').ToLower() + '\'
        if ($p.StartsWith($rr) -and $p.Length -gt $rr.Length) { return $true }
    }
    $false
}
# A row of launcher-repos.txt taken off the list, with its status files.
# ---- What a build can do. Read from the build itself (any fork, not a known list): its victory.exe's
# commands and its source. Written to repo-status\<name>.caps.txt for the launcher:
#   preload=preload | shaders+warm | shaders | warm | none | unknown (not built yet)
#   dlss=1 when its source reads VICTORY_STREAMLINE_DIR, dlssdir=<where NVIDIA's files are found, or empty>
#   exe=<its victory.exe's write time, ticks>: a newer exe means it has to be preloaded again
$sharedSdk = Join-Path (Split-Path $work -Parent) 'nvidia-sdk'
$dlssDlls = 'sl.interposer.dll', 'sl.common.dll', 'sl.dlss.dll', 'sl.dlss_g.dll', 'sl.reflex.dll', 'sl.pcl.dll', 'nvngx_dlss.dll', 'nvngx_dlssg.dll'
function Test-DlssDir($bin) { [bool]($bin -and (Test-Path -LiteralPath (Join-Path $bin 'sl.interposer.dll'))) }
function Find-DlssDir($r) {
    $c = @()
    if ($r) { $c += Join-Path $r.Dir 'nvidia-sdk\Streamline\bin\x64'; $c += Join-Path $r.Dir 'd3d12\nvidia-sdk\Streamline\bin\x64'; if ($r.Base) { $c += Join-Path $r.Base 'nvidia-sdk\Streamline\bin\x64' } }
    $c += Join-Path $sharedSdk 'Streamline\bin\x64'
    foreach ($o in Get-Repos) { $c += Join-Path $o.Dir 'nvidia-sdk\Streamline\bin\x64' }
    $c | Where-Object { Test-DlssDir $_ } | Select-Object -First 1
}
function Get-VictoryCommands($exe) {
    if (-not (Test-Path -LiteralPath $exe)) { return $null }
    $out = & $exe --help 2>&1 | ForEach-Object { "$_" }
    , @($out | ForEach-Object { if ($_ -match '^\s{2}([a-z][a-z0-9-]*)\s{2,}') { $Matches[1] } })
}
function Get-PreloadKind($cmds) {
    if ($null -eq $cmds) { 'unknown' }
    elseif ('preload' -in $cmds) { 'preload' }
    elseif ('shaders' -in $cmds -and 'warm' -in $cmds) { 'shaders+warm' }
    elseif ('shaders' -in $cmds) { 'shaders' }
    elseif ('warm' -in $cmds) { 'warm' }
    else { 'none' }
}
function Test-DlssSupport($r) {
    $dirs = @('crates', 'apps', 'src') | ForEach-Object { Join-Path $r.Dir $_ } | Where-Object { Test-Path -LiteralPath $_ }
    [bool]($dirs | ForEach-Object { Get-ChildItem -LiteralPath $_ -Recurse -Filter *.rs -ErrorAction SilentlyContinue } |
        Select-String -Pattern 'VICTORY_STREAMLINE_DIR' -SimpleMatch -List | Select-Object -First 1)
}
function Get-Driver { (Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | Sort-Object { $_.Name -notmatch 'NVIDIA' } | Select-Object -First 1).DriverVersion }
function Write-Caps($r) {
    $exe = Get-GameExe $r
    $file = Join-Path $statusDir "$($r.Name).caps.txt"
    $stamp = if (Test-Path -LiteralPath $exe) { (Get-Item -LiteralPath $exe).LastWriteTimeUtc.Ticks } else { 0 }
    $old = @{}
    if (Test-Path -LiteralPath $file) { foreach ($l in [IO.File]::ReadAllLines($file)) { if ($l -match '^(\w+)=(.*)$') { $old[$Matches[1]] = $Matches[2] } } }
    # asked again only when the exe changed (an update or rebuild)
    if ($old['exe'] -eq "$stamp" -and $old['preload'] -and $old['preload'] -ne 'unknown') { $kind = $old['preload']; $dlss = $old['dlss'] }
    elseif ($r.Kind -eq 'leonida') {
        # it translates its shaders by itself at every start; DLSS when it was built with it
        $kind = if (Test-Path -LiteralPath $exe) { 'auto' } else { 'unknown' }
        $bw = Join-Path (Split-Path $exe) 'built-with.txt'
        $dlss = if ((Test-Path -LiteralPath $bw) -and ([IO.File]::ReadAllText($bw) -match 'dlss')) { '1' } else { '0' }
    }
    else { $kind = Get-PreloadKind (Get-VictoryCommands $exe); $dlss = if (Test-DlssSupport $r) { '1' } else { '0' } }
    Write-Text $file "preload=$kind`r`ndlss=$dlss`r`ndlssdir=$(Find-DlssDir $r)`r`nexe=$stamp`r`n"
}
function Write-AllCaps {
    foreach ($r in Get-Repos) { try { Write-Caps $r } catch { } }
    Write-Text (Join-Path $statusDir '_driver.txt') "$(Get-Driver)"
}

# NVIDIA's DLSS files, once for every build: <root>\nvidia-sdk\Streamline\bin\x64. Copied from a build that
# already has them, else taken out of NVIDIA's Streamline release on GitHub (only the files needed, about
# 70 MB, read straight out of the zip on the server). Each DLL must carry NVIDIA's signature to be kept.
function Get-Range([string]$Url, [long]$First, [long]$Last) {
    $q = [Net.HttpWebRequest]::Create($Url); $q.UserAgent = 'project-mk-launcher'; $q.AddRange($First, $Last)
    $resp = $q.GetResponse()
    try {
        if ([int]$resp.StatusCode -ne 206) { throw 'the server does not give parts of the file' }
        $m = New-Object IO.MemoryStream; $resp.GetResponseStream().CopyTo($m); , $m.ToArray()
    } finally { $resp.Close() }
}
function Get-ZipFiles([string]$Url, [string]$Want, [string]$Into) {
    $h = [Net.HttpWebRequest]::Create($Url); $h.Method = 'HEAD'; $h.UserAgent = 'project-mk-launcher'
    $resp = $h.GetResponse(); $real = $resp.ResponseUri.AbsoluteUri; $len = $resp.ContentLength; $resp.Close()
    # the zip's directory is at its end: find it, then ask for each wanted file by its place
    $tailLen = [Math]::Min($len, 2MB)
    $tail = Get-Range $real ($len - $tailLen) ($len - 1)
    $end = -1
    for ($i = $tail.Length - 22; $i -ge 0; $i--) { if ($tail[$i] -eq 0x50 -and $tail[$i + 1] -eq 0x4b -and $tail[$i + 2] -eq 5 -and $tail[$i + 3] -eq 6) { $end = $i; break } }
    if ($end -lt 0) { throw 'no zip directory found' }
    $dirSize = [BitConverter]::ToUInt32($tail, $end + 12); $dirAt = [BitConverter]::ToUInt32($tail, $end + 16)
    $dir = if ($dirAt -ge $len - $tailLen) { $from = [int]($dirAt - ($len - $tailLen)); , $tail[$from..($from + $dirSize - 1)] } else { Get-Range $real $dirAt ($dirAt + $dirSize - 1) }
    $at = 0
    while ($at + 46 -le $dir.Length -and [BitConverter]::ToUInt32($dir, $at) -eq 0x02014b50) {
        $method = [BitConverter]::ToUInt16($dir, $at + 10); $packed = [BitConverter]::ToUInt32($dir, $at + 20); $size = [BitConverter]::ToUInt32($dir, $at + 24)
        $nameLen = [BitConverter]::ToUInt16($dir, $at + 28); $more = [BitConverter]::ToUInt16($dir, $at + 30) + [BitConverter]::ToUInt16($dir, $at + 32)
        $headAt = [BitConverter]::ToUInt32($dir, $at + 42)
        $name = [Text.Encoding]::UTF8.GetString($dir, $at + 46, $nameLen)
        $at += 46 + $nameLen + $more
        if ($name -notmatch $Want) { continue }
        $piece = Get-Range $real $headAt ($headAt + 30 + $nameLen + 2048 + $packed - 1)
        $dataAt = 30 + [BitConverter]::ToUInt16($piece, 26) + [BitConverter]::ToUInt16($piece, 28)
        $out = [IO.MemoryStream]::new()
        if ($method -eq 0) { $out.Write($piece, $dataAt, [int]$packed) }
        elseif ($method -eq 8) { $z = [IO.Compression.DeflateStream]::new([IO.MemoryStream]::new($piece, $dataAt, [int]$packed), [IO.Compression.CompressionMode]::Decompress); $z.CopyTo($out); $z.Close() }
        else { throw "$name is packed in an unknown way ($method)" }
        if ($out.Length -ne $size) { throw "$name came out the wrong size" }
        $rel = ($name -replace '^.*?(?=(bin/x64/|license\.txt$))', '') -replace '/', '\'
        $to = Join-Path $Into $rel
        [void][IO.Directory]::CreateDirectory((Split-Path $to -Parent))
        [IO.File]::WriteAllBytes($to, $out.ToArray())
        "  $rel  $([math]::Round($size / 1MB, 1)) MB"
    }
}
function Get-SharedDlss {
    $sl = Join-Path $sharedSdk 'Streamline'
    $bin = Join-Path $sl 'bin\x64'
    if (Test-DlssDir $bin) { return "already there: $bin" }
    $have = Get-Repos | ForEach-Object { Join-Path $_.Dir 'nvidia-sdk\Streamline' } | Where-Object { Test-DlssDir (Join-Path $_ 'bin\x64') } | Select-Object -First 1
    if ($have) {
        [void][IO.Directory]::CreateDirectory($sharedSdk)
        Copy-Item -LiteralPath $have -Destination $sharedSdk -Recurse -Force
        "copied from $have"
    } else {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
        $tag = 'v2.14.16'
        $names = ($dlssDlls | ForEach-Object { [regex]::Escape($_) }) -join '|'
        Get-ZipFiles "https://github.com/NVIDIA-RTX/Streamline/releases/download/$tag/streamline-sdk-$tag.zip" "(^|/)bin/x64/($names|[^/]*license[^/]*\.txt)$|^([^/]+/)?license\.txt$" $sl
        "from NVIDIA's GitHub (Streamline $tag)"
    }
    # loaded into the game: each must be signed by NVIDIA, else it is deleted
    foreach ($n in $dlssDlls) {
        $f = Join-Path $bin $n
        if (-not (Test-Path -LiteralPath $f)) { throw "$n is missing" }
        $sig = Get-AuthenticodeSignature -FilePath $f
        if ($sig.Status -ne 'Valid' -or "$($sig.SignerCertificate.Subject)" -notmatch 'NVIDIA') { Remove-Item -LiteralPath $f -Force; throw "$n is not signed by NVIDIA, removed" }
    }
    "signed by NVIDIA: $bin"
}
# after a build is built: what it can do, and its DLSS files when it uses DLSS and none are found
function Complete-Build($r, $log) {
    Write-Caps $r
    $c = [IO.File]::ReadAllText((Join-Path $statusDir "$($r.Name).caps.txt"))
    if ($c -match 'dlss=1' -and $c -match 'dlssdir=\r?\n') {
        Set-State $r.Name 'BUILDING' 0 "getting NVIDIA's DLSS files"
        "=== NVIDIA's DLSS files (shared)  $(Get-Date)" | Add-Content -LiteralPath $log
        try { Get-SharedDlss 2>&1 | ForEach-Object { "$_" } | Add-Content -LiteralPath $log } catch { "could not get them: $($_.Exception.Message)" | Add-Content -LiteralPath $log }
        Write-AllCaps
    }
}

function Remove-Row($name) {
    $keep = [IO.File]::ReadAllLines($config) | Where-Object { -not ($_.Contains('|') -and $_.Split('|')[0] -eq $name) }
    Write-Text $config (($keep -join "`r`n") + "`r`n")
    foreach ($ext in 'txt', 'news.txt', 'caps.txt') { Remove-Item -LiteralPath (Join-Path $statusDir "$name.$ext") -Force -ErrorAction SilentlyContinue }
}

$lock = $null
try {
    if ($Check) {
        Get-LauncherRelease
        # The launcher's own repo was once accepted as a game build (it has no game in it): take it off.
        foreach ($r in @(Get-Repos | Where-Object { $_.Kind -eq 'fork' -and $_.Name -like 'PROJECT-MK-LAUNCHER (*' })) {
            Remove-Row $r.Name
            if (Test-OwnFolder $r.Base) { Remove-Item -LiteralPath $r.Base -Recurse -Force -ErrorAction SilentlyContinue }
        }
        foreach ($r in Get-Repos) {
            $cur = Get-State $r.Name
            if ($cur -and $cur.Busy) { continue }   # an update or build is running: leave its state alone
            if (-not (Test-Path -LiteralPath (Join-Path $r.Dir '.git'))) { Set-State $r.Name 'FAILED' 0 'folder missing'; continue }
            Set-State $r.Name 'CHECKING' 0 ''
            & $git -C $r.Dir @gitQuiet fetch --quiet $r.Ref.Split('/')[0] 2>$null
            if ($LASTEXITCODE -ne 0) { Set-State $r.Name 'FAILED' 0 'could not reach GitHub'; continue }
            $n = Get-NewCount $r
            $news = Join-Path $statusDir "$($r.Name).news.txt"
            if ($n -lt 0) { Set-State $r.Name 'FAILED' 0 "branch $($r.Ref) not found"; continue }
            if ($n -gt 0) {
                # What's new: the waiting changes, newest first (hash|subject).
                $lines = & $git -C $r.Dir log --no-merges -25 --format='%h|%s' "HEAD..$($r.Ref)" 2>$null
                Write-Text $news (($lines -join "`n") + "`n")
                Set-State $r.Name 'NEW' $n (& $git -C $r.Dir log -1 --format=%s $r.Ref)
            } else {
                Remove-Item -LiteralPath $news -Force -ErrorAction SilentlyContinue
                Set-State $r.Name 'OK' 0 'up to date'
            }
        }
        Write-AllCaps
        exit 0
    }
    if ($Caps) { Write-AllCaps; exit 0 }
    if ($CheckLauncher) { Get-LauncherRelease; exit 0 }
    if ($GetDlss) {
        $dl = Join-Path $statusDir '_dlss.txt'
        Write-Text $dl "BUSY|getting NVIDIA's DLSS files|$PID"
        try {
            $msg = Get-SharedDlss | Select-Object -Last 1
            Write-Text $dl "OK|$msg|$PID"
        } catch { Write-Text $dl "FAILED|$($_.Exception.Message -replace '[|\r\n]', ' ')|$PID" }
        Write-AllCaps
        exit 0
    }

    $name = if ($Update) { $Update } else { $Build }
    if ($name) {
        $r = Get-Repos | Where-Object Name -eq $name
        if (-not $r) { exit 1 }
        if (-not (Test-Path -LiteralPath (Join-Path $r.Dir '.git'))) { Set-State $r.Name 'FAILED' 0 'folder missing'; exit 1 }
        # One job per build at a time.
        try { $lock = [IO.File]::Open((Join-Path $statusDir "$name.lock"), 'OpenOrCreate', 'ReadWrite', 'None') }
        catch { exit 0 }
        $log = Join-Path $logDir ("$($r.Name)-" + (Get-Date -Format yyyyMMdd-HHmmss) + '.log')
        if (Test-GameRunning $r) { Set-State $r.Name 'FAILED' 0 'close the game first'; exit 1 }
        $old = (& $git -C $r.Dir rev-parse HEAD).Trim()
        $exe = Get-GameExe $r
        # The saves are zipped first, so a bad update can never cost progress.
        $bk = Backup-Saves $r $(if ($Update) { 'before-update' } else { 'before-rebuild' })
        if ($bk) { "saves backed up: $bk" | Add-Content -LiteralPath $log }
        if ($Update) {
            $dirty = & $git -C $r.Dir status --porcelain --untracked-files=no
            if ($dirty) { Set-State $r.Name 'FAILED' 0 'has local edits, left alone'; exit 1 }
            Set-State $r.Name 'UPDATING' 0 'getting the new changes'
            & $git -C $r.Dir @gitQuiet fetch --quiet $r.Ref.Split('/')[0] 2>&1 | Add-Content -LiteralPath $log
            $n = Get-NewCount $r
            if ($n -lt 0) { Set-State $r.Name 'FAILED' 0 "branch $($r.Ref) not found"; exit 1 }
            if ($n -eq 0) { Set-State $r.Name 'OK' 0 'already up to date'; exit 0 }
            if (Test-Path -LiteralPath $exe) {
                $bk = Join-Path (Split-Path $exe) ('backup-' + $old.Substring(0, 7))
                [void][IO.Directory]::CreateDirectory($bk)
                Copy-Item -Force -LiteralPath $exe -Destination $bk
                "backup: $bk" | Add-Content -LiteralPath $log
            }
            & $git -C $r.Dir merge --ff-only $r.Ref 2>&1 | Add-Content -LiteralPath $log
            if ($LASTEXITCODE -ne 0) {
                & $git -C $r.Dir -c user.name=ProjectMK -c user.email=mk@localhost merge --no-edit $r.Ref 2>&1 | Add-Content -LiteralPath $log
                if ($LASTEXITCODE -ne 0) {
                    & $git -C $r.Dir merge --abort 2>&1 | Add-Content -LiteralPath $log
                    Set-State $r.Name 'FAILED' 0 'the changes clash with local ones, left as it was'
                    exit 1
                }
            }
        }
        if (Invoke-Build $r $log) {
            if ($Update -and $r.Kind -eq 'vibr') { New-VibrCache $r }
            Complete-Build $r $log
            $left = Get-NewCount $r
            if ($left -gt 0) { Set-State $r.Name 'NEW' $left 'rebuilt, updates still waiting' }
            else {
                Remove-Item -LiteralPath (Join-Path $statusDir "$($r.Name).news.txt") -Force -ErrorAction SilentlyContinue
                Set-State $r.Name 'OK' 0 $(if ($Update) { 'updated and built' } else { 'built' })
            }
            exit 0
        }
        if ($Update) {
            # Build failed: go back to the version that built, so the code and the exe match again.
            & $git -C $r.Dir reset --keep $old 2>&1 | Add-Content -LiteralPath $log
            Set-State $r.Name 'FAILED' 0 'build failed, kept the old version'
        } else { Set-State $r.Name 'FAILED' 0 $(if ($script:noRust) { $needRust } else { 'build failed, see repo-logs' }) }
        exit 1
    }

    if ($Saves) {
        $r = Get-Repos | Where-Object Name -eq $Saves
        if (-not $r) { Set-Saves 'FAILED' 'that build is not on the list'; exit 1 }
        if (-not (Get-UserSaves $r)) { Set-Saves 'FAILED' 'that build has no saves folder'; exit 1 }
        if ($Do -ne 'backup' -and (Test-GameRunning $r)) { Set-Saves 'FAILED' 'close the game first'; exit 1 }
        switch ($Do) {
            'backup' {
                Set-Saves 'BUSY' 'backing up'
                $z = Backup-Saves $r 'by-hand'
                if ($z) { Set-Saves 'OK' "backed up: $(Split-Path $z -Leaf)" } else { Set-Saves 'FAILED' 'no saves yet for this build' }
            }
            'restore' {
                $dir = Get-BackupDir $r
                $zips = @(Get-ChildItem -LiteralPath $dir -Filter "saves-$userName-*.zip" -ErrorAction SilentlyContinue | Sort-Object Name -Descending)
                if (-not $zips) { Set-Saves 'FAILED' 'no backups yet for this build'; exit 1 }
                $names = $zips | ForEach-Object {
                    $why = ($_.BaseName -split '-', 5)[4]
                    "$($_.LastWriteTime.ToString('ddd d MMM yyyy  HH:mm'))    $(if ($why) { $why -replace '-', ' ' } else { '' })    ($([math]::Max(1, [math]::Round($_.Length / 1KB))) KB)"
                }
                $i = Show-Choice "Restore saves: $($r.Name)" "Pick the backup to put back. Your saves as they are now are backed up first, so this can be undone." $names
                if ($i -lt 0) { Set-Saves 'OK' 'restore cancelled'; exit 0 }
                Set-Saves 'BUSY' 'restoring'
                [void](Backup-Saves $r 'before-restore')
                $dst = Get-UserSaves $r
                $tmp = "$dst.restoring"
                Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
                Add-Type -AssemblyName System.IO.Compression.FileSystem
                [IO.Compression.ZipFile]::ExtractToDirectory($zips[$i].FullName, $tmp)
                # the backup's title folders replace the ones there now (temp files are left as they are)
                foreach ($t in Get-ChildItem -LiteralPath $tmp -Directory) {
                    foreach ($sub in Get-ChildItem -LiteralPath $t.FullName) {
                        $to = Join-Path $dst "$($t.Name)\$($sub.Name)"
                        if (Test-Path -LiteralPath $to) { Remove-Item -LiteralPath $to -Recurse -Force }
                        [void][IO.Directory]::CreateDirectory((Split-Path $to -Parent))
                        Move-Item -LiteralPath $sub.FullName -Destination $to
                    }
                }
                Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
                Set-Saves 'OK' "restored the backup from $($zips[$i].LastWriteTime.ToString('d MMM HH:mm'))"
            }
            'import' {
                # where saves can come from: VIctory's own, the other builds, a folder or a zip
                $srcs = @()
                $own = Join-Path $env:LOCALAPPDATA 'victory\data'
                if (@(Get-TitleDirs $own).Count) { $srcs += @{ Label = "VIctory's own saves (when it runs without this launcher)"; Path = $own } }
                foreach ($o in Get-Repos | Where-Object { $_.Name -ne $r.Name }) {
                    $p = Get-UserSaves $o
                    if ($p -and @(Get-TitleDirs $p).Count) { $srcs += @{ Label = "The build $($o.Name)"; Path = $p } }
                }
                $srcs += @{ Label = 'A folder on this PC...'; Path = '?folder' }
                $srcs += @{ Label = 'A zip file...'; Path = '?zip' }
                $i = Show-Choice "Bring saves into $($r.Name)" "Where should the saves come from? They replace this build's saves; those are backed up first, so this can be undone." ($srcs | ForEach-Object { $_.Label })
                if ($i -lt 0) { Set-Saves 'OK' 'cancelled'; exit 0 }
                $path = $srcs[$i].Path
                $tmp = $null
                if ($path -eq '?folder') {
                    $dlg = New-Object System.Windows.Forms.FolderBrowserDialog
                    $dlg.Description = 'Pick the folder with the saves (a data folder, a 7952987A folder, or a saves folder).'
                    if ($dlg.ShowDialog((New-Object System.Windows.Forms.Form -Property @{ TopMost = $true })) -ne 'OK') { Set-Saves 'OK' 'cancelled'; exit 0 }
                    $path = $dlg.SelectedPath
                } elseif ($path -eq '?zip') {
                    $dlg = New-Object System.Windows.Forms.OpenFileDialog -Property @{ Filter = 'Zip files (*.zip)|*.zip'; Title = 'Pick the zip with the saves' }
                    if ($dlg.ShowDialog((New-Object System.Windows.Forms.Form -Property @{ TopMost = $true })) -ne 'OK') { Set-Saves 'OK' 'cancelled'; exit 0 }
                    $tmp = Join-Path $env:TEMP ("mk-saves-" + [guid]::NewGuid().ToString('N'))
                    Add-Type -AssemblyName System.IO.Compression.FileSystem
                    [IO.Compression.ZipFile]::ExtractToDirectory($dlg.FileName, $tmp)
                    # a zip may hold one folder with everything in it
                    $path = $tmp
                    $inner = @(Get-ChildItem -LiteralPath $tmp)
                    if ($inner.Count -eq 1 -and $inner[0].PSIsContainer -and -not @(Get-TitleDirs $tmp).Count) { $path = $inner[0].FullName }
                }
                $titles = @(Get-TitleDirs $path)
                if (-not $titles) {
                    if ($tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue }
                    Set-Saves 'FAILED' 'no saves found there (looked for a saves folder)'; exit 1
                }
                Set-Saves 'BUSY' 'bringing saves in'
                [void](Backup-Saves $r 'before-import')
                Copy-SavesIn $r $titles
                if ($tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue }
                Set-Saves 'OK' "saves brought in from $($srcs[$i].Label -replace '\.\.\.$', '')"
            }
            default { Set-Saves 'FAILED' "unknown saves job '$Do'"; exit 1 }
        }
        exit 0
    }

    if ($Delete) {
        $r = Get-Repos | Where-Object Name -eq $Delete
        if (-not $r) { exit 1 }
        try { $lock = [IO.File]::Open((Join-Path $statusDir "$Delete.lock"), 'OpenOrCreate', 'ReadWrite', 'None') } catch { exit 0 }
        if (Test-GameRunning $r) { Set-State $r.Name 'FAILED' 0 'close the game first'; exit 1 }
        Set-State $r.Name 'DELETING' 0 'backing up its saves, then deleting'
        $bk = Backup-Saves $r 'before-delete'
        # only a folder the launcher made is deleted; any other build is just taken off the list
        $folder = if ($r.Kind -in 'fork', 'leonida') { $r.Base } else { '' }
        $script:busy = $null
        Remove-Row $r.Name
        $lock.Dispose(); $lock = $null
        Remove-Item -LiteralPath (Join-Path $statusDir "$Delete.lock") -Force -ErrorAction SilentlyContinue
        $note = if ($bk) { "its saves are kept in backups\$(Split-Path (Split-Path $bk -Parent) -Leaf)" } else { 'it had no saves' }
        if ($folder -and (Test-OwnFolder $folder)) {
            Remove-Item -LiteralPath $folder -Recurse -Force -ErrorAction SilentlyContinue
            if (Test-Path -LiteralPath $folder) { Write-Text (Join-Path $statusDir '_delete.txt') "FAILED|$Delete|taken off the list, but some files could not be deleted: $folder" }
            else { Write-Text (Join-Path $statusDir '_delete.txt') "OK|$Delete|deleted; $note" }
        } else {
            Write-Text (Join-Path $statusDir '_delete.txt') "OK|$Delete|taken off the list (its folder is not the launcher's, so it was left); $note"
        }
        exit 0
    }

    if ($Add) {
        $url = $Add.Trim()
        if ($url -notmatch '^https://github\.com/([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+?)(\.git)?/?$') {
            Write-Text $addFile "FAILED|0||that is not a GitHub repo link|$PID"
            exit 1
        }
        $owner = $Matches[1]; $repoName = $Matches[2]
        if ("$owner/$repoName" -eq $launcherRepo) {
            Write-Text $addFile "FAILED|0||that is this launcher, not a game build|$PID"
            exit 1
        }
        if ('git' -in @(Get-MissingTools)) {
            Write-Text $addFile "FAILED|0||needs Git: press INSTALL TOOLS in ADD A BUILD|$PID"
            exit 1
        }
        $name = $repoName.ToUpper() + ' (' + $owner + ')'
        if (Get-Repos | Where-Object { $_.Name -eq $name }) {
            Write-Text $addFile "FAILED|0||$name is already added|$PID"
            exit 1
        }
        $base = Join-Path $reposRoot "$owner-$repoName"
        $dir = Join-Path $base 'src'
        $log = Join-Path $logDir ("add-$owner-$repoName-" + (Get-Date -Format yyyyMMdd-HHmmss) + '.log')
        Write-Text $addFile "ADDING|0||downloading $owner/$repoName|$PID"
        # A download that stopped halfway last time: start that folder again (only inside Repos).
        if ((Test-Path -LiteralPath $base) -and $base.StartsWith($reposRoot)) { Remove-Item -LiteralPath $base -Recurse -Force -ErrorAction SilentlyContinue }
        [void][IO.Directory]::CreateDirectory($base)
        & $git @gitQuiet clone --quiet "https://github.com/$owner/$repoName.git" $dir 2>&1 | Add-Content -LiteralPath $log
        # A Leonida build (ProjectLeonida/mandy and forks): the D3D12 runtime in d3d12\, started by scripts\play-d3d12.ps1.
        $leonida = (Test-Path -LiteralPath (Join-Path $dir 'd3d12\Cargo.toml')) -and (Test-Path -LiteralPath (Join-Path $dir 'scripts\play-d3d12.ps1'))
        if ($LASTEXITCODE -ne 0 -or -not ($leonida -or (Test-Path -LiteralPath (Join-Path $dir 'Cargo.toml')))) {
            Write-Text $addFile "FAILED|0||could not download it, or it is not a VIctory build|$PID"
            exit 1
        }
        # A VIctory build has the victory app (cargo build -p victory); anything else cannot run the game.
        $app = Get-ChildItem -LiteralPath $dir -Filter Cargo.toml -Recurse -Depth 3 -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -notmatch '\\target\\' -and (Select-String -LiteralPath $_.FullName -Pattern '^\s*name\s*=\s*"victory"\s*$' -Quiet) }
        if (-not $app -and -not $leonida) {
            if (Test-OwnFolder $base) { Remove-Item -LiteralPath $base -Recurse -Force -ErrorAction SilentlyContinue }
            Write-Text $addFile "FAILED|0||$owner/$repoName is not a VIctory build (it has no victory app)|$PID"
            exit 1
        }
        $branch = (& $git -C $dir rev-parse --abbrev-ref HEAD).Trim()
        # NVIDIA's DLSS files, through the build's own script (from NVIDIA's GitHub; without them it still runs).
        $sdk = Join-Path $dir $(if ($leonida) { 'd3d12\scripts\get-nvidia-sdks.ps1' } else { 'scripts\get-nvidia-sdks.ps1' })
        if (Test-Path -LiteralPath $sdk) {
            Write-Text $addFile "ADDING|0||getting NVIDIA's DLSS files|$PID"
            "=== get-nvidia-sdks.ps1  $(Get-Date)" | Add-Content -LiteralPath $log
            powershell -NoProfile -ExecutionPolicy Bypass -File $sdk *>&1 | ForEach-Object { "$_" } | Add-Content -LiteralPath $log
        }
        # Its own data folder, starting with a copy of the saves and game settings of the NVIDIA build,
        # else of the first other build that has some, else VIctory's own (when it ran without this launcher).
        $from = $null
        foreach ($o in @(Get-Repos | Sort-Object { $_.Kind -ne 'nvidia' })) {
            $p = Get-UserSaves $o
            if ($p -and (Test-Path -LiteralPath (Join-Path $p '7952987A\saves'))) { $from = Join-Path $p '7952987A'; break }
            if ($o.Base -and (Test-Path -LiteralPath (Join-Path $o.Base 'data\data\7952987A\saves'))) { $from = Join-Path $o.Base 'data\data\7952987A'; break }
        }
        if (-not $from -and (Test-Path -LiteralPath (Join-Path $env:LOCALAPPDATA 'victory\data\7952987A\saves'))) { $from = Join-Path $env:LOCALAPPDATA 'victory\data\7952987A' }
        if ($from) {
            $to = Join-Path $base 'data\data\7952987A'
            foreach ($sub in 'saves', 'storage\settings') {
                if (Test-Path -LiteralPath (Join-Path $from $sub)) {
                    [void][IO.Directory]::CreateDirectory((Join-Path $to $sub))
                    Copy-Item -Recurse -Force -Path (Join-Path ([Management.Automation.WildcardPattern]::Escape($from)) "$sub\*") -Destination (Join-Path $to $sub)
                }
            }
        }
        [IO.File]::AppendAllText($config, "$name|$dir|origin/$branch|$(if ($leonida) { 'leonida' } else { 'fork' })|$base`r`n", (New-Object Text.UTF8Encoding $false))
        Remove-Item -LiteralPath $addFile -Force -ErrorAction SilentlyContinue
        $r = Get-Repos | Where-Object Name -eq $name
        if (Invoke-Build $r $log) { Complete-Build $r $log; Set-State $name 'OK' 0 'added and built, pick its card to play it' }
        else { Set-State $name 'FAILED' 0 $(if ($script:noRust) { $needRust } else { 'added, but the build failed, see repo-logs' }) }
    }
}
finally {
    # Stopped part way (error, closed, killed by a script error): never leave a build looking busy.
    if ($script:busy) { Set-State $script:busy 'FAILED' 0 'stopped before finishing' }
    if ($Add -and (Test-Path -LiteralPath $addFile) -and ([IO.File]::ReadAllText($addFile)).StartsWith('ADDING')) { Write-Text $addFile "FAILED|0||stopped before finishing|$PID" }
    if ($lock) { $lock.Dispose() }
}
