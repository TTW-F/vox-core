# Fetch the RNNoise 0.2 full model data (never committed to Git).
#
# Usage: powershell -ExecutionPolicy Bypass -File scripts/fetch_rnnoise2_model.ps1
# The build expects:
#   models/weights/rnnoise2/rnnoise_data.c
#   models/weights/rnnoise2/rnnoise_data.h

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$modelDir = Join-Path $root 'models\weights\rnnoise2'
$modelName = 'rnnoise_data-0a8755f8e2d834eff6a54714ecc7d75f9932e845df35f8b59bc52a7cfe6e8b37'
$url = "https://media.xiph.org/rnnoise/models/$modelName.tar.gz"
$expectedSha256 = '0A8755F8E2D834EFF6A54714ECC7D75F9932E845DF35F8B59BC52A7CFE6E8B37'

New-Item -ItemType Directory -Force -Path $modelDir | Out-Null
$archive = Join-Path $env:TEMP "$modelName.tar.gz"
$extractDir = Join-Path $env:TEMP $modelName

Write-Host "Downloading $url"
Invoke-WebRequest -Uri $url -OutFile $archive
$actualSha256 = (Get-FileHash -Algorithm SHA256 $archive).Hash
if ($actualSha256 -ne $expectedSha256) {
    Remove-Item -Force $archive
    throw "RNNoise model SHA-256 mismatch: expected $expectedSha256, got $actualSha256"
}

if (Test-Path $extractDir) { Remove-Item -Recurse -Force $extractDir }
New-Item -ItemType Directory -Force -Path $extractDir | Out-Null
tar -xzf $archive -C $extractDir

Copy-Item (Join-Path $extractDir 'src\rnnoise_data.c') (Join-Path $modelDir 'rnnoise_data.c') -Force
Copy-Item (Join-Path $extractDir 'src\rnnoise_data.h') (Join-Path $modelDir 'rnnoise_data.h') -Force
Set-Content -Encoding ASCII (Join-Path $modelDir 'SHA256SUMS') "$expectedSha256  $modelName.tar.gz`n"

Write-Host "RNNoise 0.2 model ready in $modelDir (SHA-256 verified)"
