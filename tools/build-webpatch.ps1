# 一键打包双端通用轻量化前端热补丁（~1.4 MB，Windows & Android 通用）
# 用法：powershell -File tools\build-webpatch.ps1 0.4.7.2
param(
    [Parameter(Mandatory = $true, Position = 0)]
    [string]$PatchVersion
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)

if ($PatchVersion -notmatch '^\d+\.\d+\.\d+\.\d+$') {
    throw "热补丁版本号须为四段格式（如 0.4.7.2），收到：$PatchVersion"
}

Push-Location $Root
try {
    Write-Host "[1/2] 构建前端 web/dist ..." -ForegroundColor Cyan
    npm run build -w web
    if ($LASTEXITCODE -ne 0) { throw "前端构建失败(exit=$LASTEXITCODE)" }

    $outDir = Join-Path $Root "dist"
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null
    $zipPath = Join-Path $outDir "MoriTavern-v$PatchVersion-webpatch.zip"
    if (Test-Path $zipPath) { Remove-Item -Force $zipPath }

    Write-Host "[2/2] 打包热补丁 ZIP ..." -ForegroundColor Cyan
    Compress-Archive -Path (Join-Path $Root "web\dist\*") -DestinationPath $zipPath -CompressionLevel Optimal
    $item = Get-Item $zipPath
    $sha = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLower()
    Write-Host "WEBPATCH_READY: $($item.FullName)" -ForegroundColor Green
    Write-Host ("SIZE={0} ({1:N2} MB) SHA256={2}" -f $item.Length, ($item.Length / 1MB), $sha) -ForegroundColor Green
    Write-Host "上传路径: qqg-ota:/data/ota/files/Apps/MoriTavern-WebPatch/MoriTavern-v$PatchVersion-webpatch.zip" -ForegroundColor Yellow
} finally {
    Pop-Location
}
