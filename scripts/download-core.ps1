param(
    [string]$MihomoVersion = "v1.19.36",
    [string]$WintunVersion = "0.14.1"
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
$ResourcesDir = Join-Path $RepoRoot "resources"
New-Item -ItemType Directory -Force -Path $ResourcesDir | Out-Null

$TmpDir = Join-Path $env:TEMP ("mihomo_flow_dl_" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

try {
    Write-Host "Downloading Mihomo $MihomoVersion (windows-amd64)..." -ForegroundColor Cyan
    $mihomoZip = Join-Path $TmpDir "mihomo.zip"
    $mihomoUrl = "https://github.com/MetaCubeX/mihomo/releases/download/$MihomoVersion/mihomo-windows-amd64-$MihomoVersion.zip"
    Invoke-WebRequest -Uri $mihomoUrl -OutFile $mihomoZip -UseBasicParsing
    Expand-Archive -Path $mihomoZip -DestinationPath (Join-Path $TmpDir "mihomo") -Force
    $exe = Get-ChildItem -Path (Join-Path $TmpDir "mihomo") -Filter "*.exe" -Recurse | Select-Object -First 1
    if (-not $exe) { throw "mihomo.exe not found inside archive" }
    Copy-Item $exe.FullName (Join-Path $ResourcesDir "mihomo.exe") -Force

    Write-Host "Downloading Wintun $WintunVersion (amd64)..." -ForegroundColor Cyan
    $wintunZip = Join-Path $TmpDir "wintun.zip"
    $wintunUrl = "https://www.wintun.net/builds/wintun-$WintunVersion.zip"
    Invoke-WebRequest -Uri $wintunUrl -OutFile $wintunZip -UseBasicParsing
    Expand-Archive -Path $wintunZip -DestinationPath (Join-Path $TmpDir "wintun") -Force
    $dll = Join-Path $TmpDir "wintun\wintun\bin\amd64\wintun.dll"
    if (-not (Test-Path $dll)) { throw "wintun.dll not found inside archive" }
    Copy-Item $dll (Join-Path $ResourcesDir "wintun.dll") -Force

    Write-Host "Done! Assets ready in $ResourcesDir" -ForegroundColor Green
    & (Join-Path $ResourcesDir "mihomo.exe") -v
}
finally {
    Remove-Item -Recurse -Force $TmpDir -ErrorAction SilentlyContinue
}
