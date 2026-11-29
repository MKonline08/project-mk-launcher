# Builds Project MK Launcher with the toolchain in ..\work (no downloads: --offline).
#   -Test     run the unit tests instead
#   -Install  copy the new exe over "Project MK Launcher.exe" (closes the running launcher first; not while a game runs)
param([switch]$Test, [switch]$Install)
$work = Join-Path (Split-Path $PSScriptRoot -Parent) 'work'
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
$cargo = "$ve/cargo/bin/cargo.exe"
if ($Test) { & $cargo test --release --offline 2>&1 | ForEach-Object { "$_" }; exit $LASTEXITCODE }
& $cargo build --release --offline 2>&1 | ForEach-Object { "$_" }
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
if ($Install) {
    if (Get-Process victory -ErrorAction SilentlyContinue) { 'A game is running: not replacing the launcher now.'; exit 0 }
    $root = Split-Path $PSScriptRoot -Parent
    Stop-Process -Name 'Project MK Launcher' -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 800
    Copy-Item (Join-Path $PSScriptRoot 'target\release\project-mk-launcher.exe') (Join-Path $root 'Project MK Launcher.exe') -Force
    Start-Process (Join-Path $root 'Project MK Launcher.exe') -WorkingDirectory $root
    'Installed and started.'
}
