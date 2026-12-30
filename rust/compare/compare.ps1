# Runs the same steps through the C# app's code and the Rust app's code, each
# on the same throwaway Chrome folder, and compares every file they leave.
param([string]$Work = (Join-Path $env:TEMP 'cps-compare'))
$ErrorActionPreference = 'Stop'
$repo = Split-Path (Split-Path $PSScriptRoot)
$tool = Join-Path $repo 'rust\target\debug\examples\scenario.exe'
$fix = Join-Path $Work 'fix'; $art = Join-Path $Work 'art'
if (Test-Path $Work) { Remove-Item -Recurse -Force $Work }
New-Item -ItemType Directory -Force $Work | Out-Null

$old = Join-Path $Work 'old.exe'
$csc = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$options = @('/nologo', '/target:exe', '/main:ChromeProfileStudio.Scenario', "/out:$old")
foreach ($name in 'System.Windows.Forms', 'System.Drawing', 'Accessibility', 'System.Web.Extensions', 'System.Management', 'Microsoft.VisualBasic', 'System.IO.Compression') { $options += "/reference:$name.dll" }
& $csc $options (Join-Path $repo 'src\*.cs') (Join-Path $PSScriptRoot 'Scenario.cs')
if ($LASTEXITCODE -ne 0) { throw 'The C# side did not compile.' }

$chrome = Join-Path $env:ProgramFiles 'Google\Chrome\Application\chrome.exe'
# Twice: the second time each also restores the backup the other one made.
foreach ($round in 1, 2) {
    foreach ($side in 'cs', 'rs') {
        & $tool make $fix $art
        $other = Join-Path $Work ("made-" + $(if ($side -eq 'cs') { 'rs' } else { 'cs' }) + '.cpsbackup')
        # The C# app cannot read what the Rust one saves since format 2.
        if ($round -eq 2 -and $side -eq "rs") { Copy-Item $other (Join-Path $art 'other.cpsbackup') }
        $signature = Join-Path $Work 'startup-signature.json'
        New-Item -ItemType Directory -Force (Join-Path $fix 'App') | Out-Null
        if (Test-Path $signature) { Copy-Item $signature (Join-Path $fix 'App') }
        $exe = $(if ($side -eq 'cs') { $old } else { $tool })
        $said = Join-Path $Work "said-$side$round.txt"
        $arguments = $(if ($side -eq 'cs') { "`"$fix`" `"$chrome`" `"$art`"" } else { "run `"$fix`" `"$chrome`" `"$art`"" })
        $ran = Start-Process $exe $arguments -NoNewWindow -Wait -PassThru -RedirectStandardOutput $said -RedirectStandardError "$said.err"
        if ($ran.ExitCode -ne 0) { Get-Content "$said.err" -Tail 5; Get-Content $said -Tail 3; throw "$side round $round failed" }
        Copy-Item (Join-Path $fix 'App\startup-signature.json') $signature -Force
        Copy-Item (Join-Path $fix 'made.cpsbackup') (Join-Path $Work "made-$side.cpsbackup") -Force
        Move-Item $fix (Join-Path $Work "$side$round")
        Remove-Item (Join-Path $art 'other.cpsbackup') -ErrorAction SilentlyContinue
    }
    Write-Output "--- round $round, printed lines that differ"
    Compare-Object (Get-Content (Join-Path $Work "said-cs$round.txt") -Encoding utf8) (Get-Content (Join-Path $Work "said-rs$round.txt") -Encoding utf8) | ForEach-Object { "$($_.SideIndicator) $($_.InputObject)" }
    Write-Output "--- round $round, files"
    & $tool compare (Join-Path $Work "cs$round") (Join-Path $Work "rs$round")
}
