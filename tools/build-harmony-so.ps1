<#
.SYNOPSIS
    在 Windows 上为 DevEco Studio 交叉编译 MoriTavern 鸿蒙 Rust 原生库（libmori_ohos.so）。

.DESCRIPTION
    自动探测本机 DevEco Studio 自带的 HarmonyOS NDK、libclang.dll 与 Rust 交叉目标，
    编译 harmony/rust-bridge 并将产物复制到 harmony/app/entry/libs/<abi>/libmori_ohos.so：
      -Arch x86_64 : 适配 Windows 版 DevEco Studio 本地模拟器（默认推荐，先在电脑上看界面）
      -Arch arm64  : 适配纯血鸿蒙真机 / 华为官方远程真机（arm64-v8a）
      -Arch both   : 同时产出 x86_64 + arm64-v8a 双架构原生库（模拟器和真机通吃）

.EXAMPLE
    .\tools\build-harmony-so.ps1 -CheckEnv
    .\tools\build-harmony-so.ps1 -Arch x86_64
    .\tools\build-harmony-so.ps1 -Arch both -SkipWebBuild
#>
[CmdletBinding()]
param(
    [ValidateSet('x86_64', 'arm64', 'both')]
    [string]$Arch = 'x86_64',

    [string]$NdkPath = '',

    [switch]$SkipWebBuild,

    [switch]$DebugBuild,

    [switch]$CheckEnv
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$BridgeDir = Join-Path $RepoRoot 'harmony\rust-bridge'
$HarmonyAppDir = Join-Path $RepoRoot 'harmony\app'

function Write-Info([string]$Msg) {
    Write-Host "[harmony-win] $Msg" -ForegroundColor Cyan
}

function Write-Ok([string]$Msg) {
    Write-Host "[harmony-win] OK: $Msg" -ForegroundColor Green
}

function Write-Warn([string]$Msg) {
    Write-Host "[harmony-win] WARN: $Msg" -ForegroundColor Yellow
}

function Combine-Path([string]$Base, [string]$Child) {
    return [System.IO.Path]::Combine($Base, $Child)
}

function Safe-TestPath([string]$PathToCheck) {
    if ([string]::IsNullOrWhiteSpace($PathToCheck)) { return $false }
    try {
        return [System.IO.Directory]::Exists($PathToCheck) -or [System.IO.File]::Exists($PathToCheck)
    } catch {
        return $false
    }
}

function Resolve-OhosNdk([string]$ExplicitPath) {
    $candidates = New-Object System.Collections.Generic.List[string]
    if ($ExplicitPath) { $candidates.Add($ExplicitPath) }
    if ($env:OHOS_NDK_HOME) { $candidates.Add($env:OHOS_NDK_HOME) }
    if ($env:DEVECO_SDK_HOME) {
        $candidates.Add((Combine-Path $env:DEVECO_SDK_HOME 'default\openharmony\native'))
        $candidates.Add((Combine-Path $env:DEVECO_SDK_HOME 'openharmony\native'))
        $candidates.Add($env:DEVECO_SDK_HOME)
    }

    $driveRoots = @('C:\Huawei\DevEcoStudio', 'C:\Program Files\Huawei\DevEco Studio', 'D:\Program Files\Huawei\DevEco Studio', 'E:\Program Files\Huawei\DevEco Studio', 'C:\DevEco Studio', 'D:\DevEco Studio', 'E:\DevEco Studio')
    foreach ($root in $driveRoots) {
        $candidates.Add((Combine-Path $root 'sdk\default\openharmony\native'))
    }
    if ($env:LOCALAPPDATA) {
        $candidates.Add((Combine-Path $env:LOCALAPPDATA 'Huawei\Sdk\openharmony\native'))
        $sdkBase = Combine-Path $env:LOCALAPPDATA 'OpenHarmony\Sdk'
        if (Safe-TestPath $sdkBase) {
            Get-ChildItem $sdkBase -Directory -ErrorAction SilentlyContinue |
                Sort-Object Name -Descending |
                ForEach-Object { $candidates.Add((Combine-Path $_.FullName 'native')) }
        }
    }

    foreach ($cand in $candidates) {
        if (-not $cand) { continue }
        $trimmed = $cand.Trim().TrimEnd('\', '/')
        $probes = @($trimmed, (Combine-Path $trimmed 'native'))
        foreach ($p in $probes) {
            $clangExe = Combine-Path $p 'llvm\bin\clang.exe'
            $sysrootDir = Combine-Path $p 'sysroot'
            if ((Safe-TestPath $clangExe) -and (Safe-TestPath $sysrootDir)) {
                return (Resolve-Path $p).Path
            }
        }
    }
    return $null
}

function Resolve-LibClangDir([string]$OhosNativeDir) {
    $probes = New-Object System.Collections.Generic.List[string]
    if ($env:LIBCLANG_PATH) { $probes.Add($env:LIBCLANG_PATH) }
    if ($OhosNativeDir) {
        $probes.Add((Combine-Path $OhosNativeDir 'llvm\bin'))
        $probes.Add((Combine-Path $OhosNativeDir 'llvm\lib'))
    }
    $probes.Add('C:\Program Files\LLVM\bin')
    $probes.Add('D:\Program Files\LLVM\bin')
    if ($env:ANDROID_NDK_HOME) {
        $probes.Add((Combine-Path $env:ANDROID_NDK_HOME 'toolchains\llvm\prebuilt\windows-x86_64\bin'))
    }
    if ($env:LOCALAPPDATA) {
        $ndkRoot = Combine-Path $env:LOCALAPPDATA 'Android\Sdk\ndk'
        if (Safe-TestPath $ndkRoot) {
            Get-ChildItem $ndkRoot -Directory -ErrorAction SilentlyContinue |
                Sort-Object Name -Descending |
                ForEach-Object {
                    $probes.Add((Combine-Path $_.FullName 'toolchains\llvm\prebuilt\windows-x86_64\bin'))
                }
        }
    }

    foreach ($dir in $probes) {
        if (-not $dir) { continue }
        if ((Safe-TestPath (Combine-Path $dir 'libclang.dll')) -or (Safe-TestPath (Combine-Path $dir 'clang.dll'))) {
            return (Resolve-Path $dir).Path
        }
    }
    return $null
}

function Get-TargetMatrix([string]$SelectedArch) {
    $all = @{
        'x86_64' = @{
            Abi        = 'x86_64'
            RustTriple = 'x86_64-unknown-linux-ohos'
            ClangTriple = 'x86_64-linux-ohos'
            EnvSuffix  = 'x86_64_unknown_linux_ohos'
            CargoUpper = 'X86_64_UNKNOWN_LINUX_OHOS'
        }
        'arm64' = @{
            Abi        = 'arm64-v8a'
            RustTriple = 'aarch64-unknown-linux-ohos'
            ClangTriple = 'aarch64-linux-ohos'
            EnvSuffix  = 'aarch64_unknown_linux_ohos'
            CargoUpper = 'AARCH64_UNKNOWN_LINUX_OHOS'
        }
    }
    if ($SelectedArch -eq 'both') {
        return @($all['x86_64'], $all['arm64'])
    }
    return @($all[$SelectedArch])
}

# ---------------- 1. 环境自检 ----------------
Write-Info "仓库根目录：$RepoRoot"
$ndkNative = Resolve-OhosNdk -ExplicitPath $NdkPath
$libclangDir = Resolve-LibClangDir -OhosNativeDir $ndkNative
$targets = Get-TargetMatrix -SelectedArch $Arch

if ($ndkNative) {
    Write-Ok "已找到 HarmonyOS NDK：$ndkNative"
} else {
    Write-Warn "未检测到 DevEco Studio 自带的 HarmonyOS NDK（openharmony\native）"
    Write-Host "  请先安装 Windows 版 DevEco Studio（https://developer.huawei.com/consumer/cn/deveco-studio/），"
    Write-Host "  或通过参数指定 NDK 路径：.\tools\build-harmony-so.ps1 -NdkPath '<DevEco>\sdk\default\openharmony\native'"
}

if ($libclangDir) {
    Write-Ok "已找到 libclang.dll 目录：$libclangDir"
} else {
    Write-Warn "未找到 libclang.dll（rquickjs-sys bindgen 依赖）；装完 DevEco Studio 后会自动使用其内置 llvm\bin\libclang.dll"
}

$installedTargets = @(& rustup target list --installed 2>$null)
foreach ($t in $targets) {
    if ($installedTargets -contains $t.RustTriple) {
        Write-Ok "Rust 目标已安装：$($t.RustTriple)（$($t.Abi)）"
    } else {
        Write-Warn "Rust 目标未安装：$($t.RustTriple)（执行编译时将自动 rustup target add）"
    }
}

$webDistIndex = Join-Path $RepoRoot 'web\dist\index.html'
if (Test-Path $webDistIndex) {
    Write-Ok "前端内嵌产物已就绪：web\dist\index.html"
} else {
    Write-Warn "尚未构建 web\dist（执行编译时会自动运行 npm run build -w web）"
}

if ($CheckEnv) {
    if (-not $ndkNative) {
        exit 1
    }
    Write-Ok "环境检查通过！可直接运行 .\tools\build-harmony-so.ps1 -Arch $Arch"
    exit 0
}

if (-not $ndkNative) {
    throw "未找到 HarmonyOS NDK，无法开始交叉编译。请先安装 DevEco Studio 或传入 -NdkPath。"
}

# ---------------- 2. 准备前端产物与 Rust 目标 ----------------
if (-not $SkipWebBuild) {
    Write-Info "构建前端静态包（npm run build -w web）..."
    Push-Location $RepoRoot
    try {
        npm run build -w web
        if ($LASTEXITCODE -ne 0) { throw "前端构建失败（exit=$LASTEXITCODE）" }
    } finally {
        Pop-Location
    }
} elseif (-not (Test-Path $webDistIndex)) {
    throw "已指定 -SkipWebBuild，但缺少 $webDistIndex；请先去掉该参数构建一次前端。"
}

foreach ($t in $targets) {
    if ($installedTargets -notcontains $t.RustTriple) {
        Write-Info "安装 Rust 交叉编译目标：$($t.RustTriple)..."
        rustup target add $t.RustTriple
        if ($LASTEXITCODE -ne 0) { throw "安装目标 $($t.RustTriple) 失败" }
    }
}

# ---------------- 3. 生成临时 NDK .cmd 包装器并逐架构交叉编译 ----------------
$llvmBin = Join-Path $ndkNative 'llvm\bin'
$sysroot = Join-Path $ndkNative 'sysroot'
$clangExe = Join-Path $llvmBin 'clang.exe'
$clangppExe = Join-Path $llvmBin 'clang++.exe'
$arExe = Join-Path $llvmBin 'llvm-ar.exe'
$ranlibExe = Join-Path $llvmBin 'llvm-ranlib.exe'

$wrapperDir = Join-Path ([System.IO.Path]::GetTempPath()) ("mori-ohos-ndk-" + [System.Guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force -Path $wrapperDir | Out-Null

$savedEnv = @{}
function Set-TempEnv([string]$Name, [string]$Value) {
    if (-not $savedEnv.ContainsKey($Name)) {
        $savedEnv[$Name] = [Environment]::GetEnvironmentVariable($Name, 'Process')
    }
    [Environment]::SetEnvironmentVariable($Name, $Value, 'Process')
}

try {
    Set-TempEnv 'OHOS_NDK_HOME' $ndkNative
    if ($libclangDir) {
        Set-TempEnv 'LIBCLANG_PATH' $libclangDir
    }
    # 交叉编译场景下始终清空 RUSTC_WRAPPER，避免本机 sccache 包装临时 .cmd 脚本导致异常
    Set-TempEnv 'RUSTC_WRAPPER' ''

    $sysrootPosix = $sysroot.Replace('\', '/')
    $profileName = if ($DebugBuild) { 'debug' } else { 'release' }
    # OHOS musl 的 <stdlib.h> 不隐式拉取 <sys/types.h>，而 sqlite-vec.c 需要 BSD u_int*_t；
    # 用 #ifndef __ASSEMBLER__ 守卫，确保 ring 的 .S 汇编文件不受影响。
    $compatHeader = Join-Path $wrapperDir 'ohos-c-compat.h'
    @"
#ifndef __ASSEMBLER__
#include <sys/types.h>
#endif
"@ | Set-Content -Path $compatHeader -Encoding Ascii
    $compatHeaderPosix = $compatHeader.Replace('\', '/')

    foreach ($t in $targets) {
        $ccCmd = Join-Path $wrapperDir "$($t.RustTriple)-clang.cmd"
        $cxxCmd = Join-Path $wrapperDir "$($t.RustTriple)-clang++.cmd"

        @"
@echo off
"$clangExe" --target=$($t.ClangTriple) --sysroot="$sysroot" -D__MUSL__ -D_GNU_SOURCE %*
"@ | Set-Content -Path $ccCmd -Encoding Ascii

        @"
@echo off
"$clangppExe" --target=$($t.ClangTriple) --sysroot="$sysroot" -D__MUSL__ -D_GNU_SOURCE %*
"@ | Set-Content -Path $cxxCmd -Encoding Ascii

        $bindgenArgs = "--target=$($t.ClangTriple) --sysroot=$sysrootPosix -D__MUSL__ -D_GNU_SOURCE -isystem $sysrootPosix/usr/include/$($t.ClangTriple) -isystem $sysrootPosix/usr/include"

        Set-TempEnv "CC_$($t.EnvSuffix)" $ccCmd
        Set-TempEnv "CXX_$($t.EnvSuffix)" $cxxCmd
        Set-TempEnv "CFLAGS_$($t.EnvSuffix)" "-D_GNU_SOURCE -include $compatHeaderPosix"
        Set-TempEnv "AR_$($t.EnvSuffix)" $arExe
        if (Test-Path $ranlibExe) {
            Set-TempEnv "RANLIB_$($t.EnvSuffix)" $ranlibExe
        }
        Set-TempEnv "CARGO_TARGET_$($t.CargoUpper)_AR" $arExe
        Set-TempEnv "CARGO_TARGET_$($t.CargoUpper)_LINKER" $ccCmd
        Set-TempEnv "BINDGEN_EXTRA_CLANG_ARGS_$($t.EnvSuffix)" $bindgenArgs

        Write-Info "开始编译 Rust 原生库：$($t.RustTriple)（ABI: $($t.Abi)，profile: $profileName）..."
        $cargoArgs = @('build', '--manifest-path', (Join-Path $BridgeDir 'Cargo.toml'), '--target', $t.RustTriple)
        if (-not $DebugBuild) { $cargoArgs += '--release' }

        & cargo @cargoArgs
        if ($LASTEXITCODE -ne 0) {
            throw "编译 $($t.RustTriple) 失败（exit=$LASTEXITCODE）"
        }

        $soSrc = Join-Path $BridgeDir "target\$($t.RustTriple)\$profileName\libmori_ohos.so"
        if (-not (Test-Path $soSrc)) {
            throw "未找到编译产物：$soSrc"
        }

        $soDestDir = Join-Path $HarmonyAppDir "entry\libs\$($t.Abi)"
        New-Item -ItemType Directory -Force -Path $soDestDir | Out-Null
        $soDest = Join-Path $soDestDir 'libmori_ohos.so'
        Copy-Item -Path $soSrc -Destination $soDest -Force

        $mb = '{0:N2} MB' -f ((Get-Item $soDest).Length / 1MB)
        Write-Ok "已复制到 $soDest（$mb）"
    }

    Write-Host ""
    Write-Ok "全部完成！接下来直接在 DevEco Studio 打开目录："
    Write-Host "  $HarmonyAppDir" -ForegroundColor White
    Write-Host "  选好 Local Emulator（或连接真机 / 远程真机）后点顶部绿色 ▶ Run 按钮即可启动森屿酒馆！" -ForegroundColor White
} finally {
    foreach ($kv in $savedEnv.GetEnumerator()) {
        [Environment]::SetEnvironmentVariable($kv.Key, $kv.Value, 'Process')
    }
    Remove-Item -Path $wrapperDir -Recurse -Force -ErrorAction SilentlyContinue
}
