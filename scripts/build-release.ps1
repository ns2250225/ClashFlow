$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $RepoRoot
try {
    # 1. Ensure app icon exists
    if (-not (Test-Path "assets\app_icon.ico")) {
        Write-Host "[1/4] Generating Neo-Brutalist app icon..." -ForegroundColor Cyan
        & powershell -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "generate-icon.ps1")
    }

    # 2. Ensure meow-rs core and Wintun driver exist
    if (-not (Test-Path "resources\meow.exe") -or -not (Test-Path "resources\wintun.dll")) {
        Write-Host "[1/4] Downloading meow-rs core and Wintun driver..." -ForegroundColor Cyan
        & powershell -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot "download-core.ps1")
    }

    # Locate official x64 VC++ CRT redistributable DLLs required by prebuilt meow.exe
    # so ClashFlow.exe runs on clean Windows 10/11 PCs without VC++ Redistributable installed.
    function Find-VcRedistDll([string]$dllName) {
        $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
        if (Test-Path $vswhere) {
            $vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
            if ($vsPath) {
                $found = Get-ChildItem -Path (Join-Path $vsPath "VC\Redist\MSVC") -Filter $dllName -Recurse -File -ErrorAction SilentlyContinue |
                    Where-Object { $_.FullName -match '\\x64\\Microsoft\.VC14\d\.CRT\\' -and $_.FullName -notmatch 'onecore' } |
                    Sort-Object FullName -Descending |
                    Select-Object -First 1
                if ($found) { return $found.FullName }
            }
        }
        $sysPath = Join-Path $env:WINDIR "System32\$dllName"
        if (Test-Path $sysPath) { return $sysPath }
        throw "未找到 $dllName（请确认已安装 Visual Studio C++ 工具集或 Windows VC++ 运行库）"
    }

    $Msvcp140 = Find-VcRedistDll "msvcp140.dll"
    $Vcruntime140 = Find-VcRedistDll "vcruntime140.dll"
    $Vcruntime140_1 = Find-VcRedistDll "vcruntime140_1.dll"

    # 3. Build windowless TUN service binary first (statically linked CRT via .cargo/config.toml)
    Write-Host "[2/4] Building windowless TUN service (clashflow-service.exe, static CRT)..." -ForegroundColor Cyan
    cargo build -p clashflow-service --release
    if ($LASTEXITCODE -ne 0) { throw "Failed to build clashflow-service" }

    # 4. Gzip-compress runtime components for embedding into single standalone exe
    Write-Host "[3/4] Compressing runtime bundle (meow.exe + wintun.dll + service + VC++ CRT DLLs)..." -ForegroundColor Cyan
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

    Compress-Gzip "resources\meow.exe" (Join-Path $BundleDir "meow.exe.gz")
    Compress-Gzip "resources\wintun.dll" (Join-Path $BundleDir "wintun.dll.gz")
    Compress-Gzip "target\release\clashflow-service.exe" (Join-Path $BundleDir "clashflow-service.exe.gz")
    Compress-Gzip $Msvcp140 (Join-Path $BundleDir "msvcp140.dll.gz")
    Compress-Gzip $Vcruntime140 (Join-Path $BundleDir "vcruntime140.dll.gz")
    Compress-Gzip $Vcruntime140_1 (Join-Path $BundleDir "vcruntime140_1.dll.gz")

    $sha = @(
        (Get-FileHash "resources\meow.exe" -Algorithm SHA256).Hash,
        (Get-FileHash "resources\wintun.dll" -Algorithm SHA256).Hash,
        (Get-FileHash "target\release\clashflow-service.exe" -Algorithm SHA256).Hash,
        (Get-FileHash $Msvcp140 -Algorithm SHA256).Hash,
        (Get-FileHash $Vcruntime140 -Algorithm SHA256).Hash,
        (Get-FileHash $Vcruntime140_1 -Algorithm SHA256).Hash
    ) -join "-"
    [System.IO.File]::WriteAllText((Join-Path $BundleDir "bundle.sha"), $sha)

    # 5. Build single standalone GUI binary (no console window + static CRT + embedded icon + embedded core bundle)
    Write-Host "[4/4] Building single standalone ClashFlow.exe (release + embed-bundle + static CRT)..." -ForegroundColor Cyan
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
    Write-Host "Build complete! Single standalone executable ready (zero VC++ redist dependency):" -ForegroundColor Green
    Write-Host "  $OutExe ($sizeMb MB)" -ForegroundColor Yellow
}
finally {
    Pop-Location
}
