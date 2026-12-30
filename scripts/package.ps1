param(
    # The release version, usually the git tag (v1.2.3).
    [string] $Version = '1.0.0'
)

# Builds the Rust app (rust\) for every Windows flavour and packs the release files into release\:
#   ChromeProfileStudio-win-x64.zip    64-bit Windows (most PCs)
#   ChromeProfileStudio-win-x86.zip    32-bit Windows
#   ChromeProfileStudio-win-arm64.zip  ARM64 Windows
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

# The exe's own version comes from Cargo.toml, so the two must agree.
$crate = Join-Path $root 'rust'
$own = [regex]::Match([IO.File]::ReadAllText((Join-Path $crate 'Cargo.toml')), '(?m)^version = "([^"]+)"').Groups[1].Value
if (($Version -replace '^[vV]', '') -ne $own) { throw "rust\Cargo.toml says $own, not $Version." }

$flavours = @(
    @{ Target = 'x86_64-pc-windows-msvc';  Name = 'win-x64' },
    @{ Target = 'i686-pc-windows-msvc';    Name = 'win-x86' },
    @{ Target = 'aarch64-pc-windows-msvc'; Name = 'win-arm64' }
)

foreach ($flavour in $flavours) {
    # From inside rust\, where .cargo\config.toml is found.
    Push-Location $crate
    try {
        cargo build --release --locked --bin chrome-profile-studio --target $flavour.Target
        if ($LASTEXITCODE -ne 0) { throw "The $($flavour.Name) build failed." }
    } finally { Pop-Location }
    $exe = Join-Path $crate ('target\' + $flavour.Target + '\release\chrome-profile-studio.exe')

    # Unzips to one folder holding the app, its icons and a short guide.
    $folder = Join-Path $release ('stage\Chrome Profile Studio')
    if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
    New-Item -ItemType Directory -Path $folder | Out-Null
    Copy-Item $exe (Join-Path $folder 'Chrome Profile Studio.exe')
    Copy-Item (Join-Path $root 'assets\Role Icons') (Join-Path $folder 'Icons') -Recurse
    Copy-Item (Join-Path $root 'packaging\README.md') $folder

    $zip = Join-Path $release ('ChromeProfileStudio-' + $flavour.Name + '.zip')
    Compress-Archive -Path $folder -DestinationPath $zip -CompressionLevel Optimal

    if ($flavour.Name -eq 'win-x64') {
        Copy-Item $exe (Join-Path $release 'ChromeProfileStudio-win-x64.exe')
    }
}
Remove-Item -Recurse -Force (Join-Path $release 'stage')

$sums = Get-ChildItem $release -File | Sort-Object Name | ForEach-Object {
    (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant() + '  ' + $_.Name
}
[System.IO.File]::WriteAllLines((Join-Path $release 'SHA256SUMS.txt'), $sums)

Get-ChildItem $release -File | ForEach-Object { '{0,-36} {1,10:N0} bytes' -f $_.Name, $_.Length }
