# 构建正式 Windows 便携目录:dist\MoriTavern-portable-<version>\MoriTavern.exe
# -NoWeb:跳过前端构建,复用现有 web/dist(供 build.ps1 接续调用,避免重复构建)
# -KeepTarget:打包后**保留** 工作区的 target,供下次增量编译
#   (默认 False 与旧行为一致;build.ps1 默认传本开关,仅在 -Clean 时不传)
param(
    [string]$OutputDir = "",
    [switch]$NoWeb,
    [switch]$KeepTarget,
    # 发布档:--profile dist(thin LTO),产物落工作区 target\dist\。
    # 由 build.ps1 -Dist 透传;日常构建不加,走 release 档(lto=false)。
    [switch]$Dist
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
& node (Join-Path $Root "tools\mori-version.mjs") --check
if ($LASTEXITCODE -ne 0) { throw "版本或应用标识不一致，停止打包。" }
. (Join-Path $Root "tools\Write-BuildStamp.ps1")
. (Join-Path $Root "launcher/src/Portable.ps1")
$layout = Get-MoriPortableLayout -Root $Root
if ([string]::IsNullOrWhiteSpace($OutputDir)) {
    $OutputDir = $layout.Directory
} elseif (-not [System.IO.Path]::IsPathRooted($OutputDir)) {
    $OutputDir = Join-Path $Root $OutputDir
}

# [PROFILE-SPLIT + ROOT-WORKSPACE] 统一根 Cargo Workspace 产物目录:
# 日常 release(lto=false) → target\release\
# 发布 dist(thin LTO)    → target\dist\
$ProfileName = if ($Dist) { "dist" } else { "release" }
$WorkspaceTarget = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root "target" }
if (-not [IO.Path]::IsPathRooted($WorkspaceTarget)) { $WorkspaceTarget = Join-Path $Root $WorkspaceTarget }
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
        $webSourceHash = Get-WebSourceHash -RootPath $Root
        npm run build -w web
        if ($LASTEXITCODE -ne 0) { throw "前端构建失败(exit=$LASTEXITCODE)" }
    } else {
        $webSourceHash = Get-WebSourceHash -RootPath $Root
        Write-Host "[1/3] 跳过前端构建(-NoWeb),复用现有 web/dist" -ForegroundColor Yellow
        if (-not (Test-Path (Join-Path $Root "web\dist\index.html"))) {
            throw "指定了 -NoWeb 但缺少 web\dist\index.html,请先执行前端构建"
        }
    }

    $frontendHash = Get-KedaiDistHash -Root $Root
    $sourceHashFile = Join-Path $Root 'web/.build-src-hash'
    $distHashFile = Join-Path $Root 'web/.build-dist-hash'
    if ($NoWeb) {
        if (-not (Test-Path -LiteralPath $sourceHashFile -PathType Leaf) -or
            -not (Test-Path -LiteralPath $distHashFile -PathType Leaf) -or
            [IO.File]::ReadAllText($sourceHashFile).Trim() -cne $webSourceHash -or
            [IO.File]::ReadAllText($distHashFile).Trim() -cne $frontendHash) {
            throw "前端源码或 web/dist 与上次构建不一致。请去掉 -NoWeb 重新构建。"
        }
    } else {
        Set-Content -LiteralPath $sourceHashFile -Value $webSourceHash -Encoding ASCII
        Set-Content -LiteralPath $distHashFile -Value $frontendHash -Encoding ASCII
    }
    Write-Host "[2/3] 编译 Tauri release 可执行文件 ..." -ForegroundColor Green
    # 前端新鲜度检测(同 build.ps1):mori-server 编译期嵌入 web/dist,
    $DesktopExe = Join-Path $ProfileDir "mori-portable.exe"
    # 内嵌资源由 crates/mori-assets/build.rs 按前端内容增量构建。
    $ErrorActionPreference = "Continue"
    # 占用让位:运行中的 mori-portable.exe(直接跑工作区 target 产物时)会锁住链接目标,
    # 导致 cargo 报「failed to remove file ... os error 5」;编译前改名让位,无需杀进程。
    [void](Clear-KedaiLockedBuildArtifact -ExePath $DesktopExe)
    [void](Clear-KedaiLockedBuildArtifact -ExePath (Join-Path $ProfileDir "mori-desktop.exe"))
    & $env:ComSpec /d /c "cargo build --profile $ProfileName --bin mori-portable 2>&1"
    $code = $LASTEXITCODE
    $ErrorActionPreference = "Stop"
    if ($code -ne 0) { throw "Tauri 编译失败(exit=$code)" }
} finally {
    Pop-Location
}

$DesktopExe = Join-Path $ProfileDir "mori-portable.exe"
if (-not (Test-Path $DesktopExe)) {
    throw "未生成桌面可执行文件:$DesktopExe"
}

Write-Host "[3/3] 组装便携目录 ..." -ForegroundColor Green
# 使用版本独立目录，旧版文件、已运行的程序和用户目录不参与归档。
if ($layout.Version -cne (Get-MoriPortableLayout -Root $Root).Version) {
    throw "构建期间项目版本已变化，请重新构建。"
}
New-Item -ItemType Directory -Force -Path $OutputDir | Out-Null
if ((Get-Item -LiteralPath $OutputDir -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
    throw "便携版输出目录不能是链接。"
}
$targetExe = Join-Path $OutputDir "MoriTavern.exe"
foreach ($name in @('MoriTavern.exe','MoriTavern.exe.build.json','LICENSE.txt','README.txt')) {
    $file = Join-Path $OutputDir $name
    if (Test-Path -LiteralPath $file) {
        $item = Get-Item -LiteralPath $file -Force
        if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "便携版文件位置被目录或链接占用，请检查输出目录。"
        }
    }
}
# 替换前完整复制到同卷临时文件。若程序仍在运行，请关闭后重试，不挪动旧程序或用户资料。
$stagedExe = Join-Path $OutputDir ('.mori-' + [guid]::NewGuid().ToString('N') + '.tmp')
try {
    Copy-Item -LiteralPath $DesktopExe -Destination $stagedExe -ErrorAction Stop
    if (Test-Path -LiteralPath $targetExe) {
        [IO.File]::Replace($stagedExe, $targetExe, "$stagedExe.bak")
        Remove-Item -LiteralPath "$stagedExe.bak" -Force -ErrorAction SilentlyContinue
    } else {
        [IO.File]::Move($stagedExe, $targetExe)
    }
} catch {
    throw "无法替换 MoriTavern.exe，请关闭正在运行的同版本程序、检查输出目录后重试。$($_.Exception.Message)"
} finally {
    if (Test-Path -LiteralPath $stagedExe) { Remove-Item -LiteralPath $stagedExe -Force }
}

Copy-Item -LiteralPath (Join-Path $Root "LICENSE") -Destination (Join-Path $OutputDir "LICENSE.txt") -Force -ErrorAction Stop

$PortableReadme = @(
    "森屿自有部分采用 MITNC-1.0，许可全文及上游 MIT 声明见 LICENSE.txt。",
    "MoriTavern（森屿酒馆）Windows 便携版",
    "维护与二次开发：千飞夏 | 基于开源项目 Sata1949/kedai（MIT）深度二次开发",
    "",
    "1. 双击 MoriTavern.exe 启动，无需安装 Node.js 或 Rust。",
    "2. 默认配置与数据保存在 %APPDATA%\io.moritavern.client\data（首次启动可自选数据盘符，与原版 Kedai 隔离共存）。",
    "3. 升级前请备份资料。在酒馆设置的「数据与备份」中查看存储位置或恢复备份。",
    "4. 系统需要 Microsoft Edge WebView2 Runtime（Windows 10/11 通常已内置）。"
)
$PortableReadme | Set-Content -LiteralPath (Join-Path $OutputDir "README.txt") -Encoding UTF8
$stampPath = New-MoriBuildStamp -Root $Root -ExePath $targetExe -ExpectedDistHash $frontendHash
Write-Host "[指纹] 已写出 $(Split-Path $stampPath -Leaf)" -ForegroundColor Green

Write-Host "[OK] 便携目录:$OutputDir" -ForegroundColor Green
Write-Host "入口:$OutputDir\MoriTavern.exe"

# 打包完成,清除编译产物目录(释放磁盘;下次构建需重新编译)。
# **默认由 build.ps1 传 -KeepTarget 保留缓存**;只有显式 -Clean 链路才会走到删除。
# 文件被占用(如 应用仍在运行)时删除可能失败,仅警告不中止。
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
