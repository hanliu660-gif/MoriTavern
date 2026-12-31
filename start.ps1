# MoriTavern 统一启动器。仅启动与本项目版本、前端及构建指纹一致的产物。
# .\start.ps1                   浏览器预览（dist\mori-server.exe）
# .\start.ps1 -NoBrowser        启动预览服务但不打开浏览器
# .\start.ps1 -Portable         启动 dist\MoriTavern-portable-<version>\MoriTavern.exe
# -DryRun 只显示目标和是否需构建。-Build 强制重建，-NoRebuild 在校验失败时停止。
# 桌面与预览可能使用同一端口，各自的数据位置以设置中的存储管理为准。
param(
    [switch]$NoBrowser,
    [switch]$Build,
    [switch]$Portable,
    [switch]$NoRebuild,
    [switch]$DryRun
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $Root "tools\Write-BuildStamp.ps1")

# ===================== 端口解析(与服务端/launcher 同源) =====================
# 优先级与 launcher/src/main.rs 的 resolve_port 一致:PORT 环境变量 → 根 .env → 3001。
# **非法值继续回落**(不是「非法即 3001」):launcher 在 PORT 解析失败时会读 .env,
# 启动脚本若直接回 3001,就会与真正启动的服务端端口分叉。
# 旧实现 8 处硬编码 3001,用户设 PORT 后健康检查/打开浏览器/旧实例检测全部对着错端口。
function Resolve-MoriPort {
    $candidates = @()
    if (-not [string]::IsNullOrWhiteSpace($env:PORT)) {
        $candidates += $env:PORT
    }
    $envFile = Join-Path $Root ".env"
    if (Test-Path -LiteralPath $envFile) {
        foreach ($line in Get-Content -LiteralPath $envFile -ErrorAction SilentlyContinue) {
            if ($line -match '^\s*(?:export\s+)?PORT\s*=\s*(.+?)\s*$') {
                # 与 launcher::parse_port 同口径:去掉行尾注释与引号
                $candidates += ($Matches[1] -split '#', 2)[0].Trim().Trim('"').Trim("'")
                break
            }
        }
    }
    foreach ($raw in $candidates) {
        $parsed = 0
        if ([int]::TryParse($raw, [ref]$parsed) -and $parsed -ge 1 -and $parsed -le 65535) {
            return $parsed
        }
    }
    return 3001
}
$Port = Resolve-MoriPort
. (Join-Path $Root "launcher/src/Portable.ps1")
if ($Build -and $NoRebuild) { throw "-Build 和 -NoRebuild 不能同时使用。" }
$layout = Get-MoriPortableLayout -Root $Root
$artifact = if ($Portable) { $layout.Exe } else { $layout.ServerExe }
$NeedBuild = [bool]$Build
if (-not $NeedBuild) {
    try {
        Assert-MoriArtifact -Root $Root -ExePath $artifact -CheckSources
    } catch {
        $NeedBuild = $true
    }
}
if ($DryRun) {
    Write-Host "[DryRun] port=$Port"
    if ($Portable) {
        Write-Host "[DryRun] desktop=$artifact"
    } else {
        Write-Host "[DryRun] server=$artifact"
        Write-Host "[DryRun] webDist=$(Join-Path $Root 'web/dist/index.html')"
    }
    Write-Host "[DryRun] needBuild=$NeedBuild"
    exit 0
}
if ($NeedBuild) {
    if ($NoRebuild) { throw "缺少当前产物、版本不匹配或源码已更新。请重新构建后再启动。" }
    Write-Host "[构建] 正在生成当前版本的 MoriTavern …" -ForegroundColor Yellow
    if ($Portable) {
        & (Join-Path $Root "build.ps1")
    } else {
        & (Join-Path $Root "build.ps1") -TestOnly
    }
    if (-not $?) { throw "构建失败，未启动任何旧版本。" }
    Assert-MoriArtifact -Root $Root -ExePath $artifact -CheckSources
}

if ($Portable) {
    Write-Host "[启动] $artifact" -ForegroundColor Green
    # 显式空值阻止继承测试版网页目录或从项目 .env 覆盖内置界面。
    $launch = New-Object System.Diagnostics.ProcessStartInfo
    $launch.FileName = $artifact
    $launch.WorkingDirectory = $layout.Directory
    $launch.UseShellExecute = $false
    $launch.EnvironmentVariables['KEDAI_WEB_DIST'] = ''
    $child = [System.Diagnostics.Process]::Start($launch)
    if (-not $child) { throw "无法启动 MoriTavern。" }
    $child.Dispose()
    Write-Host "[OK] 已启动 MoriTavern。桌面默认数据目录为 %APPDATA%\io.moritavern.client\data，自选位置见存储管理。" -ForegroundColor Green
    exit 0
}

$ServerExe = $artifact
Write-Host "========== MoriTavern Browser Preview ==========" -ForegroundColor Cyan

function Test-PortOccupied {
    $listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, $Port)
    try {
        $listener.Start()
        return $false
    } catch [System.Net.Sockets.SocketException] {
        return $true
    } finally {
        $listener.Stop()
    }
}

# 就绪必须来自本次启动的进程，不能把另一程序的 HTTP 200 当成 MoriTavern 启动成功。
function Test-ServerRunning([System.Diagnostics.Process]$ExpectedProcess) {
    $ExpectedProcess.Refresh()
    if ($ExpectedProcess.HasExited) { return $false }
    $owners = @(Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue |
        Where-Object { $_.LocalAddress -eq '127.0.0.1' -or $_.LocalAddress -eq '0.0.0.0' } |
        Select-Object -ExpandProperty OwningProcess -Unique)
    if ($owners.Count -ne 1 -or $owners[0] -ne $ExpectedProcess.Id) { return $false }
    try {
        $resp = Invoke-WebRequest -Uri "http://127.0.0.1:$Port/api/health" -UseBasicParsing -TimeoutSec 2
        $body = $resp.Content | ConvertFrom-Json
        return $resp.StatusCode -eq 200 -and $body.ok -eq $true
    } catch { return $false }
}

if (Test-PortOccupied) {
    throw "端口 $Port 已被现有实例占用，请先关闭它后再启动测试版；本脚本未结束任何现有进程。"
}

Write-Host "[启动] mori-server.exe $ServerExe" -ForegroundColor Green
$prevWebDist = $env:KEDAI_WEB_DIST
$env:KEDAI_WEB_DIST = Join-Path $Root "web\dist"
try {
    $proc = Start-Process -FilePath $ServerExe -WorkingDirectory $Root -PassThru -WindowStyle Hidden
    # 持有本次创建的进程句柄，退出时不重新按 PID 或进程名查找目标。
    $null = $proc.Handle
} finally {
    if ($null -eq $prevWebDist) {
        Remove-Item Env:\KEDAI_WEB_DIST -ErrorAction SilentlyContinue
    } else {
        $env:KEDAI_WEB_DIST = $prevWebDist
    }
}

try {
    $deadline = (Get-Date).AddSeconds(60)
    while ((Get-Date) -lt $deadline) {
        if (Test-ServerRunning $proc) { break }
        if ($proc.HasExited) { throw "本次启动的服务已退出，退出码 $($proc.ExitCode)，请查看 logs/ 目录。" }
        Start-Sleep -Milliseconds 400
    }
    if (-not (Test-ServerRunning $proc)) {
        throw "本次启动的服务未能就绪，请查看 logs/ 目录。"
    }
    Write-Host "[OK] 服务已就绪 → http://127.0.0.1:$Port" -ForegroundColor Green
    if (-not $NoBrowser) { Start-Process "http://127.0.0.1:$Port/" }
    Write-Host "==================================" -ForegroundColor Cyan
    Write-Host "按任意键退出(将同时关闭本次启动的服务)…"
    $null = $Host.UI.RawUI.ReadKey("NoEcho,IncludeKeyDown")
} finally {
    $proc.Refresh()
    if (-not $proc.HasExited) {
        $proc.Kill()
        Write-Host "[OK] 本次启动的服务已关闭。"
    }
}
