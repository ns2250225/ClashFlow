$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $RepoRoot
try {
    # 1. Ensure app icon exists
    if (-not (Test-Path "assets\app_icon.ico")) {
        Write-Host "[1/4] Generating Neo-Brutalist app icon..." -ForegroundColor Cyan
        & powershell -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "generate-icon.ps1")
    }

    # 2. Ensure Mihomo core and Wintun driver exist
    if (-not (Test-Path "resources\mihomo.exe") -or -not (Test-Path "resources\wintun.dll")) {
        Write-Host "[1/4] Downloading Mihomo core and Wintun driver..." -ForegroundColor Cyan
        & powershell -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "download-core.ps1")
    }

    # 3. Build windowless TUN service binary first
    Write-Host "[2/4] Building windowless TUN service (clashflow-service.exe)..." -ForegroundColor Cyan
    cargo build -p clashflow-service --release
    if ($LASTEXITCODE -ne 0) { throw "Failed to build clashflow-service" }

    # 4. Gzip-compress runtime components for embedding into single standalone exe
    Write-Host "[3/4] Compressing runtime bundle (mihomo.exe + wintun.dll + service)..." -ForegroundColor Cyan
    $BundleDir = Join-Path $RepoRoot "target\bundle"
    New-Item -ItemType Directory -Force -Path $BundleDir | Out-Null

    function Compress-Gzip($src, $dst) {
        $inStream = [System.IO.File]::OpenRead((Resolve-Path $src))
        try {
            $outStream = [System.IO.File]::Create($dst)
            try {
                $gz = New-Object System.IO.Compression.GZipStream($outStream, [System.IO.Compression.CompressionLevel]::Optimal)
                try {
                    $inStream.CopyTo($gz)
                } finally { $gz.Dispose() }
            } finally { $outStream.Dispose() }
        } finally { $inStream.Dispose() }
    }

    Compress-Gzip "resources\mihomo.exe" (Join-Path $BundleDir "mihomo.exe.gz")
    Compress-Gzip "resources\wintun.dll" (Join-Path $BundleDir "wintun.dll.gz")
    Compress-Gzip "target\release\clashflow-service.exe" (Join-Path $BundleDir "clashflow-service.exe.gz")

    $sha = @(
        (Get-FileHash "resources\mihomo.exe" -Algorithm SHA256).Hash,
        (Get-FileHash "resources\wintun.dll" -Algorithm SHA256).Hash,
        (Get-FileHash "target\release\clashflow-service.exe" -Algorithm SHA256).Hash
    ) -join "-"
    [System.IO.File]::WriteAllText((Join-Path $BundleDir "bundle.sha"), $sha)

    # 5. Build single standalone GUI binary (no console window + embedded icon + embedded core bundle)
    Write-Host "[4/4] Building single standalone ClashFlow.exe (release + embed-bundle)..." -ForegroundColor Cyan
    cargo build -p clashflow-app --release --features embed-bundle
    if ($LASTEXITCODE -ne 0) { throw "Failed to build clashflow-app" }

    $DistDir = Join-Path $RepoRoot "dist"
    New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

    $OutExe = Join-Path $DistDir "ClashFlow.exe"
    try {
        Copy-Item "target\release\clashflow.exe" $OutExe -Force -ErrorAction Stop
    } catch {
        $AltExe = Join-Path $DistDir "ClashFlow-new.exe"
        Copy-Item "target\release\clashflow.exe" $AltExe -Force
        Write-Warning "dist\ClashFlow.exe 正在运行中被占用，已将新版本输出至: $AltExe（退出托盘中的旧版本后替换即可）"
        $OutExe = $AltExe
    }

    $sizeMb = [Math]::Round((Get-Item $OutExe).Length / 1MB, 2)
    Write-Host ""
    Write-Host "Build complete! Single standalone executable ready:" -ForegroundColor Green
    Write-Host "  $OutExe ($sizeMb MB)" -ForegroundColor Yellow
}
finally {
    Pop-Location
}
