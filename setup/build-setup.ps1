# Builds Project-MK-Setup.exe (the installer) around the launcher already built in ..\launcher-rs.
# Same offline toolchain as build-launcher.ps1. Output: target\release\project-mk-setup.exe
$root = Split-Path $PSScriptRoot -Parent
$work = Join-Path $root 'work'
$tc = Join-Path $work 'toolchain'
$msvc = Join-Path $tc 'msvc'
$vc = Get-ChildItem (Join-Path $msvc 'VC/Tools/MSVC') -Directory | Sort-Object Name -Descending | Select-Object -First 1
$sr = Join-Path $msvc 'Windows Kits/10'
$sdk = Get-ChildItem (Join-Path $sr 'Lib') -Directory | Sort-Object Name -Descending | Select-Object -First 1
$env:PATH = "$(Join-Path $vc.FullName 'bin/Hostx64/x64');$(Join-Path $sr ('bin/' + $sdk.Name + '/x64'));$env:PATH"
$env:INCLUDE = ((@(Join-Path $vc.FullName 'include')) + (@('ucrt', 'shared', 'um', 'winrt') | ForEach-Object { Join-Path $sr ('Include/' + $sdk.Name + '/' + $_) })) -join ';'
$env:LIB = ((@(Join-Path $vc.FullName 'lib/x64')) + (@('ucrt', 'um') | ForEach-Object { Join-Path $sr ('Lib/' + $sdk.Name + '/' + $_ + '/x64') })) -join ';'
$ve = Join-Path $work 'victory-env'
$env:CARGO_HOME = "$ve/cargo"; $env:RUSTUP_HOME = "$ve/rustup"; $env:RUSTUP_TOOLCHAIN = '1.98.1-x86_64-pc-windows-msvc'
Set-Location $PSScriptRoot
$ldir = if (Test-Path (Join-Path $root 'launcher-rs')) { Join-Path $root 'launcher-rs' } else { $root }
$launcher = Join-Path $ldir 'target\release\project-mk-launcher.exe'
if (-not (Test-Path $launcher)) { 'Build the launcher first (launcher-rs\build-launcher.ps1).'; exit 1 }
# icon (drawn by the launcher) and version info -> setup.res
$ver = ((Get-Content (Join-Path $ldir 'Cargo.toml') | Where-Object { $_ -match '^version' } | Select-Object -First 1) -replace '.*"(.*)".*', '$1')
$nums = ($ver.Split('.') + '0') -join ','
& $launcher --write-icon (Join-Path $PSScriptRoot 'setup.ico')
Start-Sleep -Milliseconds 500
@"
1 ICON "setup.ico"
1 VERSIONINFO
FILEVERSION $nums
PRODUCTVERSION $nums
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "Project MK"
      VALUE "FileDescription", "Project MK Launcher Setup"
      VALUE "FileVersion", "$ver"
      VALUE "ProductName", "Project MK Launcher"
      VALUE "ProductVersion", "$ver"
      VALUE "OriginalFilename", "Project-MK-Setup.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"@ | Set-Content -Encoding ascii (Join-Path $PSScriptRoot 'setup.rc')
rc.exe /nologo /fo setup.res setup.rc
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$cargo = "$ve/cargo/bin/cargo.exe"
& $cargo build --release --offline 2>&1 | ForEach-Object { "$_" }
exit $LASTEXITCODE
