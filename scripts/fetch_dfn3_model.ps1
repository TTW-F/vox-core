# Fetch the official DeepFilterNet3 model (never committed to Git).
#
# Usage: powershell -ExecutionPolicy Bypass -File scripts/fetch_dfn3_model.ps1
# The runtime expects:
#   models/weights/deepfilternet3/DeepFilterNet3_onnx.tar.gz

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$modelDir = Join-Path $root 'models\weights\deepfilternet3'
$modelFile = Join-Path $modelDir 'DeepFilterNet3_onnx.tar.gz'
$url = 'https://raw.githubusercontent.com/Rikorose/DeepFilterNet/v0.5.6/models/DeepFilterNet3_onnx.tar.gz'
$expectedSha256 = 'C94D91F70911001C946E0FABB4AA9ADC37045F45A03B56008CB0C8244CB63616'

New-Item -ItemType Directory -Force -Path $modelDir | Out-Null
Write-Host "Downloading $url"
Invoke-WebRequest -Uri $url -OutFile $modelFile
$actualSha256 = (Get-FileHash -Algorithm SHA256 $modelFile).Hash
if ($actualSha256 -ne $expectedSha256) {
    Remove-Item -Force $modelFile
    throw "DeepFilterNet3 model SHA-256 mismatch: expected $expectedSha256, got $actualSha256"
}
Set-Content -Encoding ASCII (Join-Path $modelDir 'SHA256SUMS') "$expectedSha256  DeepFilterNet3_onnx.tar.gz`n"
Write-Host "DeepFilterNet3 model ready in $modelDir (SHA-256 verified)"
