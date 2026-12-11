param(
    # Dev builds stay in dist\ until they are tested. Pass -Publish to put the
    # app on the desktop where it is actually used.
    [switch] $Publish
)

$ErrorActionPreference = 'Stop'

$sourcePath = Join-Path $PSScriptRoot 'Program.cs'
$htmlPath = Join-Path $PSScriptRoot 'ui.html'
$outputDirectory = Join-Path $PSScriptRoot 'dist'
$outputPath = Join-Path $outputDirectory 'Chrome Bulk Profile Creator.exe'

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

    $sources = @($stagedProgram)
    foreach ($name in @('ChromeEngine.cs', 'ChromePictures.cs', 'ChromeButtons.cs', 'ChromeArchive.cs', 'ChromeProjects.cs', 'ChromeDialogs.cs', 'ProfilePanel.cs', 'ChromeTaskbar.cs')) {
        $sources += (Join-Path $PSScriptRoot $name)
    }

    $references = @(
        'System.Windows.Forms.dll',
        'System.Drawing.dll',
        'Accessibility.dll',
        'System.Web.Extensions.dll',
        'Microsoft.VisualBasic.dll'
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
                   ('/out:' + $outputPath))
    foreach ($reference in $references) { $arguments += ('/reference:' + $reference) }

    $iconPath = Join-Path $PSScriptRoot 'app.ico'
    if (-not (Test-Path $iconPath)) { $iconPath = Join-Path (Split-Path $PSScriptRoot -Parent) 'app.ico' }
    if (Test-Path $iconPath) { $arguments += ('/win32icon:' + $iconPath) }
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
$appFolder = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Chrome Profile Icon Changer'
$handy = Join-Path $appFolder 'Chrome Profile Studio.exe'
if (-not $Publish) {
    Write-Output "Built $outputPath"
    Write-Output "Not published (pass -Publish to update $handy)"
    return
}
try {
    Copy-Item $outputPath $handy -Force
    Write-Output "Built $outputPath"
    Write-Output "Ready to run: $handy"
}
catch {
    Write-Output "Built $outputPath"
    Write-Output "Could not refresh $handy (is it running?): $($_.Exception.Message)"
}
