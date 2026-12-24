param(
    # Dev builds stay in dist\ until they are tested. Pass -Publish to put the
    # app in the folder where it is actually used.
    [switch] $Publish,
    # The folder -Publish copies the exe to. Made if it is missing.
    [string] $AppFolder = (Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'Chrome Profile Studio'),
    # Which Windows the exe targets. anycpu runs as 64-bit on 64-bit Windows,
    # 32-bit on 32-bit Windows, and natively on ARM64 (.NET Framework 4.8.1).
    [ValidateSet('anycpu', 'x64', 'x86')]
    [string] $Platform = 'anycpu',
    # Shown in the exe's Properties > Details. Release builds pass the tag.
    [string] $Version = '1.0.0'
)

$ErrorActionPreference = 'Stop'

# This script lives in scripts\; everything else is found from the repo root.
$root = Split-Path $PSScriptRoot -Parent

$sourcePath = Join-Path $root 'src\Program.cs'
$htmlPath = Join-Path $root 'ui\ui.html'
$outputDirectory = Join-Path (Join-Path $root 'dist') $Platform
$outputPath = Join-Path $outputDirectory 'Chrome Profile Studio.exe'
$numericVersion = ($Version -replace '^[vV]', '') -replace '[^0-9.].*$', ''
if ($numericVersion -notmatch '^\d+(\.\d+){0,3}$') { throw "Version must look like 1.2.3, not '$Version'." }

New-Item -ItemType Directory -Path $outputDirectory -Force | Out-Null

# The HTML interface is baked into the executable, so the app ships as one file.
$sourceText = [System.IO.File]::ReadAllText($sourcePath)
$htmlText = [System.IO.File]::ReadAllText($htmlPath)
$encodedHtml = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($htmlText))
$sourceText = $sourceText.Replace('__PROFILE_STUDIO_UI_BASE64__', $encodedHtml)

$staging = Join-Path ([System.IO.Path]::GetTempPath()) ('cps-build-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $staging -Force | Out-Null
try {
    $stagedProgram = Join-Path $staging 'Program.cs'
    [System.IO.File]::WriteAllText($stagedProgram, $sourceText, (New-Object Text.UTF8Encoding($false)))

    # Name, version and copyright for the exe's Properties > Details tab.
    $stagedInfo = Join-Path $staging 'AssemblyInfo.cs'
    $info = @(
        'using System.Reflection;',
        '[assembly: AssemblyTitle("Chrome Profile Studio")]',
        '[assembly: AssemblyProduct("Chrome Profile Studio")]',
        '[assembly: AssemblyDescription("Create, organise, picture, park and restore Chrome profiles.")]',
        ('[assembly: AssemblyCopyright("Copyright (c) ' + (Get-Date).Year + ' Salman Akmal")]'),
        ('[assembly: AssemblyVersion("' + $numericVersion + '")]'),
        ('[assembly: AssemblyFileVersion("' + $numericVersion + '")]'),
        ('[assembly: AssemblyInformationalVersion("' + ($Version -replace '^[vV]', '') + '")]')
    )
    [System.IO.File]::WriteAllLines($stagedInfo, $info, (New-Object Text.UTF8Encoding($false)))

    $sources = @($stagedProgram, $stagedInfo)
    foreach ($name in @('ChromeEngine.cs', 'ChromeSignature.cs', 'ClickShield.cs', 'ChromeBackup.cs', 'BackupDialogs.cs', 'ChromePictures.cs', 'ChromeButtons.cs', 'ChromeArchive.cs', 'ChromeProjects.cs', 'ChromeDialogs.cs', 'ProfilePanel.cs', 'ChromeTaskbar.cs', 'ChromeBadges.cs', 'ChromeLive.cs')) {
        $sources += (Join-Path (Join-Path $root 'src') $name)
    }

    $references = @(
        'System.Windows.Forms.dll',
        'System.Drawing.dll',
        'Accessibility.dll',
        'System.Web.Extensions.dll',
        'System.Management.dll',
        'Microsoft.VisualBasic.dll',
        'System.IO.Compression.dll'
    )

    # csc.exe rather than Add-Type, because only the compiler itself can put
    # the app's icon into the executable. Without it Windows shows the blank
    # generic .exe icon everywhere the icon is read from the file: Explorer,
    # Alt-Tab, the taskbar, and anything pinned to it.
    $netVersion = 'v4.0.30319'
    $csc = Join-Path $env:WINDIR (Join-Path 'Microsoft.NET' (Join-Path 'Framework64' (Join-Path $netVersion 'csc.exe')))
    if (-not (Test-Path $csc)) {
        $csc = Join-Path $env:WINDIR (Join-Path 'Microsoft.NET' (Join-Path 'Framework' (Join-Path $netVersion 'csc.exe')))
    }
    if (-not (Test-Path $csc)) { throw "The C# compiler was not found at $csc" }

    $arguments = @('/nologo', '/target:winexe', '/optimize+', '/warnaserror+',
                   ('/platform:' + $Platform), ('/out:' + $outputPath))
    foreach ($reference in $references) { $arguments += ('/reference:' + $reference) }

    $iconPath = Join-Path $root 'assets\app.ico'
    if (Test-Path $iconPath) { $arguments += ('/win32icon:' + $iconPath); $arguments += ('/resource:' + $iconPath + ',app.ico') }
    else { Write-Warning 'app.ico was not found, so the executable will have no icon.' }

    foreach ($source in $sources) { $arguments += $source }

    $result = & $csc $arguments
    if ($LASTEXITCODE -ne 0) {
        $result | ForEach-Object { Write-Output $_ }
        throw "The build failed."
    }
}
finally {
    Remove-Item -Recurse -Force $staging -ErrorAction SilentlyContinue
}

# The app folder the user runs it from: the exe beside its Icons folder.
# The source lives apart from it, so the app folder holds no code.
$handy = Join-Path $AppFolder 'Chrome Profile Studio.exe'
if (-not $Publish) {
    Write-Output "Built $outputPath"
    Write-Output "Not published (pass -Publish to update $handy)"
    return
}
try {
    New-Item -ItemType Directory -Path $AppFolder -Force | Out-Null
    Copy-Item $outputPath $handy -Force
    Write-Output "Built $outputPath"
    Write-Output "Ready to run: $handy"
}
catch {
    Write-Output "Built $outputPath"
    Write-Output "Could not refresh $handy (is it running?): $($_.Exception.Message)"
}
