param(
    # The release version, usually the git tag (v1.2.3).
    [string] $Version = '1.0.0'
)

# Builds every Windows flavour and packs the release files into release\:
#   ChromeProfileStudio-win-x64.zip    64-bit Windows (most PCs)
#   ChromeProfileStudio-win-x86.zip    32-bit Windows
#   ChromeProfileStudio-win-arm64.zip  ARM64 Windows (the Any CPU build)
#   ChromeProfileStudio-win-x64.exe    the 64-bit exe on its own
#   SHA256SUMS.txt                     checksums of all of the above
# File names carry no version, so releases/latest/download/<name> is a
# download link that never changes.

$ErrorActionPreference = 'Stop'
# This script lives in scripts\; outputs go to the repo root.
$root = Split-Path $PSScriptRoot -Parent
$release = Join-Path $root 'release'
if (Test-Path $release) { Remove-Item -Recurse -Force $release }
New-Item -ItemType Directory -Path $release | Out-Null

$flavours = @(
    @{ Platform = 'x64';    Name = 'win-x64' },
    @{ Platform = 'x86';    Name = 'win-x86' },
    @{ Platform = 'anycpu'; Name = 'win-arm64' }
)

foreach ($flavour in $flavours) {
    & (Join-Path $PSScriptRoot 'build.ps1') -Platform $flavour.Platform -Version $Version | Out-Null
    $exe = Join-Path $root ('dist\' + $flavour.Platform + '\Chrome Profile Studio.exe')
    if (-not (Test-Path $exe)) { throw "The $($flavour.Platform) build produced no exe." }

    # Unzips to one folder holding the app, its icons and a short guide.
    $folder = Join-Path $release ('stage\Chrome Profile Studio')
    if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
    New-Item -ItemType Directory -Path $folder | Out-Null
    Copy-Item $exe $folder
    Copy-Item (Join-Path $root 'assets\Role Icons') (Join-Path $folder 'Icons') -Recurse
    Copy-Item (Join-Path $root 'packaging\README.md') $folder

    $zip = Join-Path $release ('ChromeProfileStudio-' + $flavour.Name + '.zip')
    Compress-Archive -Path $folder -DestinationPath $zip -CompressionLevel Optimal

    if ($flavour.Platform -eq 'x64') {
        Copy-Item $exe (Join-Path $release 'ChromeProfileStudio-win-x64.exe')
    }
}
Remove-Item -Recurse -Force (Join-Path $release 'stage')

$sums = Get-ChildItem $release -File | Sort-Object Name | ForEach-Object {
    (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant() + '  ' + $_.Name
}
[System.IO.File]::WriteAllLines((Join-Path $release 'SHA256SUMS.txt'), $sums)

Get-ChildItem $release -File | ForEach-Object { '{0,-36} {1,10:N0} bytes' -f $_.Name, $_.Length }
