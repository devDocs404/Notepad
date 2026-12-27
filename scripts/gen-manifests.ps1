# Generates Scoop and Winget package manifests from Cargo.toml and dist\SHA256SUMS.txt.
# Usage: pwsh scripts/gen-manifests.ps1 [-SumsPath dist\SHA256SUMS.txt] [-OutDir dist\manifests]
param(
  [string]$SumsPath = 'dist\SHA256SUMS.txt',
  [string]$OutDir = 'dist\manifests'
)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if (-not (Test-Path $SumsPath)) { throw "Checksums file not found: $SumsPath (run scripts/package.ps1 first)" }

$hashes = @{}
foreach ($line in Get-Content $SumsPath) {
  if ($line -match '^([0-9a-fA-F]{64})\s+(.+)$') { $hashes[$Matches[2].Trim()] = $Matches[1].ToLower() }
}

$repo = 'https://github.com/devDocs404/Notepad'
$baseUrl = "$repo/releases/download/v$version"
$x64Zip = "Notepad-$version-portable.zip"
$x64Setup = "Notepad-$version-setup.exe"
$arm64Zip = "Notepad-$version-arm64-portable.zip"
$arm64Setup = "Notepad-$version-arm64-setup.exe"
if (-not $hashes[$x64Zip] -or -not $hashes[$x64Setup]) { throw "Expected $x64Zip and $x64Setup in $SumsPath" }

$scoopDir = Join-Path $OutDir 'scoop'
$wingetDir = Join-Path $OutDir 'winget'
New-Item -ItemType Directory -Force $scoopDir, $wingetDir | Out-Null

$scoopArch = [ordered]@{ '64bit' = [ordered]@{ url = "$baseUrl/$x64Zip"; hash = $hashes[$x64Zip] } }
$scoopAutoArch = [ordered]@{ '64bit' = [ordered]@{ url = "$repo/releases/download/v`$version/Notepad-`$version-portable.zip" } }
if ($hashes[$arm64Zip]) {
  $scoopArch['arm64'] = [ordered]@{ url = "$baseUrl/$arm64Zip"; hash = $hashes[$arm64Zip] }
  $scoopAutoArch['arm64'] = [ordered]@{ url = "$repo/releases/download/v`$version/Notepad-`$version-arm64-portable.zip" }
}
$scoop = [ordered]@{
  version      = $version
  description  = "Fast, native Win32 text editor and document viewer rebuilt in Rust, with Windows 11 styling and Markdown preview."
  homepage     = $repo
  license      = 'MIT'
  architecture = $scoopArch
  bin          = 'Notepad.exe'
  shortcuts    = @(, @('Notepad.exe', 'Notepad'))
  checkver     = 'github'
  autoupdate   = [ordered]@{
    architecture = $scoopAutoArch
    hash         = [ordered]@{ url = "$repo/releases/download/v`$version/SHA256SUMS.txt" }
  }
}
$scoop | ConvertTo-Json -Depth 6 | Set-Content (Join-Path $scoopDir 'notepad.json') -Encoding utf8NoBOM

$id = 'devDocs404.Notepad'
$date = (Get-Date).ToString('yyyy-MM-dd')
"# yaml-language-server: `$schema=https://aka.ms/winget-manifest.version.1.6.0.schema.json`nPackageIdentifier: $id`nPackageVersion: $version`nDefaultLocale: en-US`nManifestType: version`nManifestVersion: 1.6.0" | Set-Content (Join-Path $wingetDir "$id.yaml") -Encoding utf8NoBOM

$installers = "  - Architecture: x64`n    InstallerUrl: $baseUrl/$x64Setup`n    InstallerSha256: $($hashes[$x64Setup].ToUpper())"
if ($hashes[$arm64Setup]) {
  $installers += "`n  - Architecture: arm64`n    InstallerUrl: $baseUrl/$arm64Setup`n    InstallerSha256: $($hashes[$arm64Setup].ToUpper())"
}
"# yaml-language-server: `$schema=https://aka.ms/winget-manifest.installer.1.6.0.schema.json`nPackageIdentifier: $id`nPackageVersion: $version`nInstallerType: inno`nScope: user`nUpgradeBehavior: install`nReleaseDate: $date`nInstallers:`n$installers`nManifestType: installer`nManifestVersion: 1.6.0" | Set-Content (Join-Path $wingetDir "$id.installer.yaml") -Encoding utf8NoBOM

"# yaml-language-server: `$schema=https://aka.ms/winget-manifest.defaultLocale.1.6.0.schema.json`nPackageIdentifier: $id`nPackageVersion: $version`nPackageLocale: en-US`nPublisher: devDocs404`nPublisherUrl: $repo`nPublisherSupportUrl: $repo/issues`nPackageName: Notepad`nPackageUrl: $repo`nLicense: MIT`nLicenseUrl: $repo/blob/main/LICENSE`nShortDescription: Fast, native Win32 text editor and document viewer rebuilt in Rust, with Windows 11 styling and Markdown preview.`nTags:`n  - editor`n  - markdown`n  - notepad`n  - rust`n  - text-editor`nManifestType: defaultLocale`nManifestVersion: 1.6.0" | Set-Content (Join-Path $wingetDir "$id.locale.en-US.yaml") -Encoding utf8NoBOM

Write-Output "Generated Scoop and Winget manifests in $OutDir for v$version"
