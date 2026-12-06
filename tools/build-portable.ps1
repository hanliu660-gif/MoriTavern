# 构建正式 Windows 便携目录:dist\MoriTavern-portable\MoriTavern.exe
# -NoWeb:跳过前端构建,复用现有 web/dist(供 build.ps1 接续调用,避免重复构建)
# -KeepTarget:打包后**保留** server-rs\src-tauri 的 target,供下次增量编译
#   (默认 False 与旧行为一致;build.ps1 默认传本开关,仅在 -Clean 时不传)
param(
    [string]$OutputDir = "",
    [switch]$NoWeb,
    [switch]$KeepTarget,
    # 发布档:--profile dist(thin LTO),产物落 src-tauri\target\dist\。
    # 由 build.ps1 -Dist 透传;日常构建不加,走 release 档(lto=false)。
    [switch]$Dist
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
. (Join-Path $Root "tools\Write-BuildStamp.ps1")
if ([string]::IsNullOrWhiteSpace($OutputDir)) {
    $OutputDir = Join-Path $Root "dist\MoriTavern-portable"
} elseif (-not [System.IO.Path]::IsPathRooted($OutputDir)) {
    $OutputDir = Join-Path $Root $OutputDir
}

# [PROFILE-SPLIT + ROOT-WORKSPACE] 统一根 Cargo Workspace 产物目录:
# 日常 release(lto=false) → target\release\
# 发布 dist(thin LTO)    → target\dist\
$ProfileName = if ($Dist) { "dist" } else { "release" }
$WorkspaceTarget = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root "target" }
$ProfileDir = Join-Path $WorkspaceTarget $ProfileName

# 统一清理 MSVC vcvars 环境变量,与 build.ps1 / 普通终端保持一致指纹,防止 C 依赖与 19 万行后端级联重编
foreach ($vcVar in @('VCINSTALLDIR', 'VCToolsInstallDir', 'VSINSTALLDIR', 'VisualStudioVersion')) {
    if (Test-Path "Env:\$vcVar") { Remove-Item "Env:\$vcVar" -ErrorAction SilentlyContinue }
}

Write-Host "========== MoriTavern Portable Build ==========" -ForegroundColor Cyan
Push-Location $Root
try {
    if (-not $NoWeb) {
        Write-Host "[1/3] 构建前端 ..." -ForegroundColor Green
        if (-not (Test-Path (Join-Path $Root "node_modules"))) {
            npm install
            if ($LASTEXITCODE -ne 0) { throw "npm install 失败(exit=$LASTEXITCODE)" }
        }
        npm run build -w web
        if ($LASTEXITCODE -ne 0) { throw "前端构建失败(exit=$LASTEXITCODE)" }
    } else {
        Write-Host "[1/3] 跳过前端构建(-NoWeb),复用现有 web/dist" -ForegroundColor Yellow
        if (-not (Test-Path (Join-Path $Root "web\dist\index.html"))) {
            throw "指定了 -NoWeb 但缺少 web\dist\index.html,请先执行前端构建"
        }
    }

    Write-Host "[2/3] 编译 Tauri release 可执行文件 ..." -ForegroundColor Green
    # 前端新鲜度检测(同 build.ps1):kedai-server 编译期嵌入 web/dist,
    # 清掉 kedai-server 指纹防止增量编译复用旧前端(不触发全量重编)。
    $DistIndex = Join-Path $Root "web\dist\index.html"
    $DesktopExe = Join-Path $ProfileDir "kedai-portable.exe"
    if ((Test-Path $DistIndex) -and (Test-Path $DesktopExe)) {
        $distTime = (Get-Item $DistIndex).LastWriteTime
        $exeTime = (Get-Item $DesktopExe).LastWriteTime
        # [CLEAN-REMOVED] 2026-10-31:删掉 cargo clean -p kedai-server(理由见 build.ps1 同段)。
        # build.rs 的 rerun-if-changed 已能感知 web/dist 变化;clean 会删光 release/incremental 缓存。
        Write-Host "[信息] 前端更新由 build.rs 自动触发重编(不再 cargo clean)" -ForegroundColor DarkGray
    }
    # 独立二进制名避免已运行的开发版锁住 kedai-desktop.exe。
    # 与 build.ps1 同款处理:cargo 进度写 stderr,PS 5.1 在 EAP=Stop 下会包成
    # NativeCommandError 中止脚本,且经 powershell -File 调用时退出码可能为 0(失败被吞)。
    # 经 cmd 内联合并流,成败以退出码判断,保证失败如实传播。
    $ErrorActionPreference = "Continue"
    # 占用让位:运行中的 kedai-portable.exe(直接跑 src-tauri\target 产物时)会锁住链接目标,
    # 导致 cargo 报「failed to remove file ... os error 5」;编译前改名让位,无需杀进程。
    [void](Clear-KedaiLockedBuildArtifact -ExePath $DesktopExe)
    [void](Clear-KedaiLockedBuildArtifact -ExePath (Join-Path $ProfileDir "kedai-desktop.exe"))
    & $env:ComSpec /d /c "cargo build --profile $ProfileName --bin kedai-portable 2>&1"
    $code = $LASTEXITCODE
    $ErrorActionPreference = "Stop"
    if ($code -ne 0) { throw "Tauri 编译失败(exit=$code)" }
} finally {
    Pop-Location
}

$DesktopExe = Join-Path $ProfileDir "kedai-portable.exe"
if (-not (Test-Path $DesktopExe)) {
    throw "未生成桌面可执行文件:$DesktopExe"
}

Write-Host "[3/3] 组装便携目录 ..." -ForegroundColor Green
# 优先单文件热替换 MoriTavern.exe(旧进程仍在运行时 Windows 允许对 exe 改名让位,不会因目录句柄被占而 Move-Item 失败),
# 同时顺手清理已解锁的历史 *.old* 残留文件,保持便携目录干净。
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null
Get-ChildItem -Path $OutputDir -Filter "MoriTavern*.old*" -ErrorAction SilentlyContinue | ForEach-Object {
    Remove-Item -Force $_.FullName -ErrorAction SilentlyContinue
}
$targetExe = Join-Path $OutputDir "MoriTavern.exe"
try {
    Copy-Item $DesktopExe $targetExe -Force -ErrorAction Stop
} catch [System.IO.IOException] {
    $staleExe = Join-Path $OutputDir "MoriTavern.old.exe"
    if (Test-Path $staleExe) {
        try {
            Remove-Item -Force $staleExe -ErrorAction Stop
        } catch {
            $staleExe = Join-Path $OutputDir ("MoriTavern.old.{0}.exe" -f [DateTime]::Now.ToString("HHmmss"))
        }
    }
    Move-Item $targetExe $staleExe -Force -ErrorAction Stop
    Copy-Item $DesktopExe $targetExe -Force -ErrorAction Stop
    Write-Host "[提示] 旧 MoriTavern.exe 正在运行,已热替换为新版本(旧文件改名 $(Split-Path $staleExe -Leaf) 让位,重启应用即生效)" -ForegroundColor Yellow
}

# 构建指纹 sidecar:与 dist\kedai-server.exe.build.json 同算法,
# start.ps1 / launcher 启动前比对两者 dist_hash 即可判断测试版与便携版是否同步
$stampPath = Write-KedaiBuildStamp -Root $Root -ExePath (Join-Path $OutputDir "MoriTavern.exe")
Write-Host "[指纹] 已写出 $(Split-Path $stampPath -Leaf)" -ForegroundColor Green

$PortableReadme = @(
    "MoriTavern（森屿酒馆）Windows 便携版",
    "维护与二次开发：千飞夏 | 基于开源项目 Sata1949/kedai（MIT）深度二次开发",
    "",
    "1. 双击 MoriTavern.exe 启动，无需安装 Node.js 或 Rust。",
    "2. 默认配置与数据保存在 %APPDATA%\io.moritavern.client\data（首次启动可自选数据盘符，与原版 Kedai 隔离共存）。",
    "3. 若便携目录来自项目根目录，首次启动会幂等复制项目 data；不会删除源数据，也不会覆盖已使用的桌面数据。",
    "4. 系统需要 Microsoft Edge WebView2 Runtime（Windows 10/11 通常已内置）。"
)
$PortableReadme | Set-Content -Path (Join-Path $OutputDir "README.txt") -Encoding UTF8

Write-Host "[OK] 便携目录:$OutputDir" -ForegroundColor Green
Write-Host "入口:$OutputDir\MoriTavern.exe"

# 打包完成,清除编译产物目录(释放磁盘;下次构建需重新编译)。
# **默认由 build.ps1 传 -KeepTarget 保留缓存**;只有显式 -Clean 链路才会走到删除。
# 文件被占用(如 Kedai.exe 仍在运行)时删除可能失败,仅警告不中止。
# server-rs 产物目录:构建可能把后端产物外置(CARGO_TARGET_DIR)——2026-09-13 批次 1 起跟随;
# **但外置目录可能与他人共用**(本机 D:\kedai-build 下挂着 Android 构建的 junction 目标
# android-app-build),整删会连带删掉 → APK 构建报「无法创建目录」。故外置时只清 cargo 子目录。
$DefaultWorkspaceTarget = Join-Path $Root "target"
if ($WorkspaceTarget -eq $DefaultWorkspaceTarget) {
    $CleanDirs = @($WorkspaceTarget)
} else {
    $CleanDirs = @(
        (Join-Path $WorkspaceTarget "debug"), (Join-Path $WorkspaceTarget "release"),
        (Join-Path $WorkspaceTarget "dist"),
        (Join-Path $WorkspaceTarget "tmp"), (Join-Path $WorkspaceTarget "CACHEDIR.TAG"),
        (Join-Path $WorkspaceTarget ".rustc_info.json")
    )
    Write-Host "[提示] 外置产物目录只清 cargo 子目录,保留同目录下其它数据: $WorkspaceTarget" -ForegroundColor DarkGray
}
if ($KeepTarget) {
    Write-Host "[保留] 编译缓存:$WorkspaceTarget(默认;要回收磁盘请加 -Clean)" -ForegroundColor DarkGray
} else {
foreach ($dir in $CleanDirs) {
    if (Test-Path $dir) {
        try {
            Remove-Item -Recurse -Force $dir -ErrorAction Stop
            Write-Host "[清理] 已删除 $dir" -ForegroundColor Yellow
        } catch {
            Write-Host "[警告] 清理 $dir 失败: $($_.Exception.Message)" -ForegroundColor Yellow
        }
    }
}
}

# src-tauri\target 删除后,之前 Android 构建在 jniLibs 里留的 .so 符号链接会悬空,
# 导致后续压缩/备份仓库报「系统找不到指定的路径」并中断;此处一并清理
# (派生文件,见 gen/android/app/.gitignore 的 jniLibs 规则,下次 Android 构建自动重建)。
Clear-KedaiDanglingJniLibs -Root $Root | Out-Null
