# Project MK Launcher: check, update and add game builds. Everything is built from source here.
#   -Check             fetch every build in launcher-repos.txt and count the new changes
#   -Update <name>     back up victory.exe, merge the new changes, rebuild (goes back if the build fails)
#   -Build <name>      rebuild only
#   -Add <github url>  download a VIctory fork's source, give it its own folder (with a copy of the saves), build it
#   -AddFromClipboard  the same with a link copied to the clipboard
#   -PickGame          ask for the game folder (first start) and save it for every build
#   -Setup             install what building needs and this PC lacks (Git, Rust, Visual Studio Build Tools) with winget
#   -SelfUpdate <exe> -WaitPid <pid>  replace the launcher with the newest release of its own GitHub repo, then start it
# Status per build: work\repo-status\<name>.txt = "state|new changes|head|note|pid"; logs in work\repo-logs.
# The launcher's own newest release: work\repo-status\_launcher.txt = "tag|exe download link" (written by -Check).
# New builds go in <root>\Repos\<owner>-<repo>: src (the code) plus their own data, cache and runs.
# Never writes to the game folder. Game builds are built from source; the only exe downloaded is the launcher's own release.
param([switch]$Check, [string]$Update = '', [string]$Build = '', [string]$Add = '', [switch]$AddFromClipboard, [switch]$PickGame, [switch]$Setup,
      [string]$SelfUpdate = '', [int]$WaitPid = 0)
$ErrorActionPreference = 'Continue'
$work = $PSScriptRoot
$config = Join-Path $work 'launcher-repos.txt'
$statusDir = Join-Path $work 'repo-status'
$logDir = Join-Path $work 'repo-logs'
$reposRoot = Join-Path (Split-Path $work -Parent) 'Repos'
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
        $asset = $rel.assets | Where-Object { $_.name -like '*.exe' } | Select-Object -First 1
        if ($rel.tag_name -and $asset) { Write-Text $launcherFile "$($rel.tag_name)|$($asset.browser_download_url)" }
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
if ($AddFromClipboard) { $Add = (Get-Clipboard -Raw); if (-not $Add) { $Add = 'none' } }

if (-not (Test-Path -LiteralPath $config)) {
    $rows = @('# name|repo folder|update from|kind|data folder (kind: vibr, nvidia or fork)')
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
    [pscustomobject]@{ State = $f[0]; Busy = ($f[0] -in 'CHECKING', 'UPDATING', 'BUILDING', 'ADDING') -and $alive }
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
    $script:busy = if ($state -in 'CHECKING', 'UPDATING', 'BUILDING', 'ADDING') { $name } else { $null }
}
function Get-NewCount($r) {
    $n = & $git -C $r.Dir rev-list --count "HEAD..$($r.Ref)" 2>$null
    if ($LASTEXITCODE -ne 0) { return -1 }
    [int]$n
}
function Test-GameRunning($r) {
    $dir = $r.Dir.TrimEnd('\').ToLower() + '\'
    # A game started as administrator hides its path: count it as running to be safe.
    [bool](Get-Process victory -ErrorAction SilentlyContinue | Where-Object { -not $_.Path -or $_.Path.ToLower().StartsWith($dir) })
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

$lock = $null
try {
    if ($Check) {
        Get-LauncherRelease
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
        $exe = Join-Path $r.Dir 'target\release\victory.exe'
        if ($Update) {
            $dirty = & $git -C $r.Dir status --porcelain --untracked-files=no
            if ($dirty) { Set-State $r.Name 'FAILED' 0 'has local edits, left alone'; exit 1 }
            Set-State $r.Name 'UPDATING' 0 'getting the new changes'
            & $git -C $r.Dir @gitQuiet fetch --quiet $r.Ref.Split('/')[0] 2>&1 | Add-Content -LiteralPath $log
            $n = Get-NewCount $r
            if ($n -lt 0) { Set-State $r.Name 'FAILED' 0 "branch $($r.Ref) not found"; exit 1 }
            if ($n -eq 0) { Set-State $r.Name 'OK' 0 'already up to date'; exit 0 }
            if (Test-Path -LiteralPath $exe) {
                $bk = Join-Path $r.Dir ('target\release\backup-' + $old.Substring(0, 7))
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

    if ($Add) {
        $url = $Add.Trim()
        if ($url -notmatch '^https://github\.com/([A-Za-z0-9_.-]+)/([A-Za-z0-9_.-]+?)(\.git)?/?$') {
            Write-Text $addFile "FAILED|0||that is not a GitHub repo link|$PID"
            exit 1
        }
        $owner = $Matches[1]; $repoName = $Matches[2]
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
        if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath (Join-Path $dir 'Cargo.toml'))) {
            Write-Text $addFile "FAILED|0||could not download it, or it is not a VIctory build|$PID"
            exit 1
        }
        $branch = (& $git -C $dir rev-parse --abbrev-ref HEAD).Trim()
        # NVIDIA's DLSS files, through the build's own script (from NVIDIA's GitHub; without them it still runs).
        $sdk = Join-Path $dir 'scripts\get-nvidia-sdks.ps1'
        if (Test-Path -LiteralPath $sdk) {
            Write-Text $addFile "ADDING|0||getting NVIDIA's DLSS files|$PID"
            "=== get-nvidia-sdks.ps1  $(Get-Date)" | Add-Content -LiteralPath $log
            powershell -NoProfile -ExecutionPolicy Bypass -File $sdk *>&1 | ForEach-Object { "$_" } | Add-Content -LiteralPath $log
        }
        # Its own data folder, starting with a copy of the NVIDIA build's saves and game settings.
        $nvRow = Get-Repos | Where-Object Kind -eq 'nvidia' | Select-Object -First 1
        if ($nvRow -and $nvRow.Base) {
            # the saves of whoever adds it (each Windows user has their own), else the shared ones
            $from = Join-Path $nvRow.Base ('data\users\' + ($env:USERNAME -replace '[^\w.-]', '_') + '\7952987A')
            if (-not (Test-Path -LiteralPath $from)) { $from = Join-Path $nvRow.Base 'data\data\7952987A' }
            $to = Join-Path $base 'data\data\7952987A'
            foreach ($sub in 'saves', 'storage\settings') {
                if (Test-Path -LiteralPath (Join-Path $from $sub)) {
                    [void][IO.Directory]::CreateDirectory((Join-Path $to $sub))
                    Copy-Item -Recurse -Force -Path (Join-Path ([Management.Automation.WildcardPattern]::Escape($from)) "$sub\*") -Destination (Join-Path $to $sub)
                }
            }
        }
        [IO.File]::AppendAllText($config, "$name|$dir|origin/$branch|fork|$base`r`n", (New-Object Text.UTF8Encoding $false))
        Remove-Item -LiteralPath $addFile -Force -ErrorAction SilentlyContinue
        $r = Get-Repos | Where-Object Name -eq $name
        if (Invoke-Build $r $log) { Set-State $name 'OK' 0 'added and built, pick its card to play it' }
        else { Set-State $name 'FAILED' 0 $(if ($script:noRust) { $needRust } else { 'added, but the build failed, see repo-logs' }) }
    }
}
finally {
    # Stopped part way (error, closed, killed by a script error): never leave a build looking busy.
    if ($script:busy) { Set-State $script:busy 'FAILED' 0 'stopped before finishing' }
    if ($Add -and (Test-Path -LiteralPath $addFile) -and ([IO.File]::ReadAllText($addFile)).StartsWith('ADDING')) { Write-Text $addFile "FAILED|0||stopped before finishing|$PID" }
    if ($lock) { $lock.Dispose() }
}
