# Builds the Windows package of the new app into dist\next\:
#   Notepad-next-<version>-windows-<arch>-portable.zip   the exe + license, no install
# The macOS and Linux packages: packaging/macos/build.sh, packaging/linux/build.sh.
# Works in Windows PowerShell 5.1 and in pwsh.
# Usage: scripts/package-next.ps1 [-Arch x64|arm64]
param([ValidateSet('x64', 'arm64')][string]$Arch = 'x64')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

$version = (Select-String -Path crates\np-desktop\Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$target = if ($Arch -eq 'arm64') { 'aarch64-pc-windows-msvc' } else { 'x86_64-pc-windows-msvc' }
cargo build --release --locked -p np-desktop --target $target
if ($LASTEXITCODE) { throw 'cargo build failed' }
$build = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }

$dist = Join-Path $root 'dist\next'
$stage = Join-Path $dist "stage-$Arch"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force $stage | Out-Null
Copy-Item (Join-Path $build "$target\release\notepad-next.exe") $stage
Copy-Item LICENSE (Join-Path $stage 'LICENSE.txt')
$zip = Join-Path $dist "Notepad-next-$version-windows-$Arch-portable.zip"
Compress-Archive -Path "$stage\*" -DestinationPath $zip -Force
Remove-Item $stage -Recurse -Force
Get-Item $zip | ForEach-Object { '{0,10:N0}  {1}' -f $_.Length, $_.Name }
