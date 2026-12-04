#Requires -Version 5.0
<#
.SYNOPSIS
    Stages frontend dist, hover-monitor-service.exe, and verified PawnIO
    redistributables into src-tauri/resources/ before the Tauri NSIS bundle.
.DESCRIPTION
    External redistributables are cached in vendor/ and ALWAYS verified against
    pinned lowercase SHA-256 hashes; the script throws on mismatch or failure.
.PARAMETER SkipFrontend
    Skip `npm run build` (frontend already built).
#>
param(
    [switch]$SkipFrontend
)

$ErrorActionPreference = 'Stop'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot
try {
    function Get-FileSha256([string]$Path) {
        (Get-FileHash -Algorithm SHA256 -Path $Path).Hash.ToLowerInvariant()
    }

    function Assert-FileHash([string]$Path, [string]$Expected, [string]$Label) {
        if (-not (Test-Path $Path)) {
            throw "$Label is missing: $Path"
        }
        $actual = Get-FileSha256 $Path
        if ($actual -ne $Expected) {
            throw "${Label}: SHA-256 mismatch for $Path`n  expected: $Expected`n  actual:   $actual"
        }
        Write-Host "  OK  $Label ($Path)"
    }

    function Get-Redistributable([string]$Url, [string]$CachePath) {
        if (-not (Test-Path $CachePath)) {
            New-Item -ItemType Directory -Force -Path (Split-Path -Parent $CachePath) | Out-Null
            Write-Host "Downloading $Url -> $CachePath"
            Invoke-WebRequest -Uri $Url -OutFile $CachePath -UseBasicParsing
        }
        else {
            Write-Host "Using cached $CachePath"
        }
    }

    # 1. Frontend
    if (-not $SkipFrontend) {
        Write-Host "Building frontend (npm run build)..."
        npm run build
        if ($LASTEXITCODE -ne 0) {
            throw "npm run build failed with exit code $LASTEXITCODE"
        }
    }

    # 2. Hover monitor service binary
    Write-Host "Building hover-monitor-service (cargo)..."
    cargo build --manifest-path src-tauri/Cargo.toml -p hover-monitor-service --release
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build hover-monitor-service failed with exit code $LASTEXITCODE"
    }

    # 3. Resource directories
    New-Item -ItemType Directory -Force -Path 'src-tauri/resources' | Out-Null
    New-Item -ItemType Directory -Force -Path 'src-tauri/resources/modules' | Out-Null
    New-Item -ItemType Directory -Force -Path 'src-tauri/resources/redist' | Out-Null
    New-Item -ItemType Directory -Force -Path 'vendor' | Out-Null

    # 4. Stage service binary
    Copy-Item -Force 'src-tauri/target/release/hover-monitor-service.exe' 'src-tauri/resources/hover-monitor-service.exe'

    # 5. PawnIO_setup.exe (vendor cache first, verified SHA-256)
    $pawnioSetupCache = 'vendor/PawnIO_setup.exe'
    $pawnioSetupUrl   = 'https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe'
    $pawnioSetupSha   = '1f519a22e47187f70a1379a48ca604981c4fcf694f4e65b734aaa74a9fba3032'
    Get-Redistributable $pawnioSetupUrl $pawnioSetupCache
    Assert-FileHash $pawnioSetupCache $pawnioSetupSha 'PawnIO_setup.exe'
    Copy-Item -Force $pawnioSetupCache 'src-tauri/resources/redist/PawnIO_setup.exe'

    # 6. PawnIO modules zip (vendor cache first, verified SHA-256, extract .bin files)
    $modulesZipCache = 'vendor/release_0_2_12.zip'
    $modulesZipUrl   = 'https://github.com/namazso/PawnIO.Modules/releases/download/0.2.12/release_0_2_12.zip'
    $modulesZipSha   = '09698897ce19b92f1043a2e322cfcf0b1fe823e0b576971b178a65244fb0af9d'
    Get-Redistributable $modulesZipUrl $modulesZipCache
    Assert-FileHash $modulesZipCache $modulesZipSha 'release_0_2_12.zip'

    $extractDir = Join-Path ([IO.Path]::GetTempPath()) ("hover-monitor-pawnio-modules-" + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Force -Path $extractDir | Out-Null
    try {
        Expand-Archive -Path $modulesZipCache -DestinationPath $extractDir -Force

        $moduleHashes = [ordered]@{
            'AMDFamily17.bin' = 'dae74615761b78bdf064dfb3e136252ddcc6fc727d88f14738d0e5800d427a91'
            'IntelMSR.bin'    = '30a5a302283de1e080dfee99e686eca91d7e53e911095cb91a320fb961f1ce12'
        }
        foreach ($name in $moduleHashes.Keys) {
            $extracted = Get-ChildItem -Path $extractDir -Recurse -Filter $name | Select-Object -First 1
            if (-not $extracted) {
                throw "$name not found inside $modulesZipCache"
            }
            Assert-FileHash $extracted.FullName $moduleHashes[$name] $name
            Copy-Item -Force $extracted.FullName (Join-Path 'src-tauri/resources/modules' $name)
        }
    }
    finally {
        Remove-Item -Recurse -Force $extractDir -ErrorAction SilentlyContinue
    }

    Write-Host "Bundle resources staged under src-tauri/resources/."
}
finally {
    Pop-Location
}
