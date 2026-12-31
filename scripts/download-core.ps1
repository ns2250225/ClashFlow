param(
    [string]$MeowVersion = "v0.34.1"
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$ResourcesDir = Join-Path $RepoRoot "resources"
New-Item -ItemType Directory -Force -Path $ResourcesDir | Out-Null

$TmpDir = Join-Path $env:TEMP ("clashflow_dl_" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

try {
    Write-Host "Downloading meow-rs $MeowVersion (x86_64-pc-windows-msvc)..." -ForegroundColor Cyan
    $meowZip = Join-Path $TmpDir "meow.zip"
    $meowUrl = "https://github.com/meow-rs/meow-rs/releases/download/$MeowVersion/meow-$MeowVersion-x86_64-pc-windows-msvc.zip"
    Invoke-WebRequest -Uri $meowUrl -OutFile $meowZip -UseBasicParsing
    Expand-Archive -Path $meowZip -DestinationPath (Join-Path $TmpDir "meow") -Force

    $exe = Get-ChildItem -Path (Join-Path $TmpDir "meow") -Filter "meow.exe" -Recurse | Select-Object -First 1
    if (-not $exe) { throw "meow.exe not found inside archive" }
    Copy-Item $exe.FullName (Join-Path $ResourcesDir "meow.exe") -Force

    $dll = Get-ChildItem -Path (Join-Path $TmpDir "meow") -Filter "wintun.dll" -Recurse | Select-Object -First 1
    if ($dll) {
        Copy-Item $dll.FullName (Join-Path $ResourcesDir "wintun.dll") -Force
    } else {
        Write-Warning "wintun.dll not found inside meow archive; meow.exe also embeds signed wintun.dll fallback."
    }

    Write-Host "Done! Assets ready in $ResourcesDir" -ForegroundColor Green
    & (Join-Path $ResourcesDir "meow.exe") --version
}
finally {
    Remove-Item -Recurse -Force $TmpDir -ErrorAction SilentlyContinue
}
