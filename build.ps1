# Kedai 一键构建脚本(默认双端同步)
# 1) 构建前端 web/dist(Vue 3 + Vite)
# 2) 编译 Rust 后端(内嵌 web/dist 的单二进制 kedai-server.exe)→ dist\
# 3) 默认继续构建便携版 dist\Kedai-portable\Kedai.exe:两版各自把编译那一刻的
#    web/dist 冻结进二进制,分开构建必然漂移,因此双端同步产出是默认行为而非选项。
#
# 用法:
#   .\build.ps1               # 前端 + Rust release + 便携版(双端同步;发布/交付/日常构建用这条)
#   .\build.ps1 -Fast         # 快速日常构建(跳过 LTO 全局内联,秒级链接,构建立省近 5 分钟;日常迭代首选)
#   .\build.ps1 -TestOnly     # 仅测试版(快速迭代);结尾会警告便携版未同步
#   .\build.ps1 -Dev          # 前端 + Rust debug(供 cargo run 开发调试;保留编译缓存,仅按需清 kedai-server 指纹)
#   .\build.ps1 -NoWeb        # 复用现有 web/dist,仅重编 Rust(双端)
#   .\build.ps1 -Tauri        # 双端同步之外再追加 NSIS 安装包(需 tauri CLI)
#   .\build.ps1 -WithPortable # 兼容旧用法;双端同步已是默认,此开关为无操作
#   .\build.ps1 -Clean        # 构建成功后额外清掉 target 回收磁盘(默认保留,下次增量)
#   .\build.ps1 -Parallel     # 后端与便携版两条 release 链接并行(需 >=8 GB 空闲内存,见 -ParallelMinFreeGB)
#
# 前端新鲜度:web/dist 在编译期经 include_dir! 嵌入 kedai-server(见 server-rs/src/api/mod.rs),
# 由 server-rs/build.rs 声明 rerun-if-changed 保证 cargo 感知;脚本另做 mtime 检测兜底。
# 末尾保留 target 以复用增量(2026-10-26 起):此前每次构建后整删 target,导致
# 「314 个 crate 全量冷编」,实测一次 12m33s。改默认保留后,未改动的 crate 直接复用,
# 只有自身 crate + 链接重做。**新鲜度不依赖删 target**:web/dist 嵌入由 build.rs 的
# rerun-if-changed 保证;需要回收磁盘时显式加 -Clean。
#
# 构建指纹:每个 dist 产物写出 <exe>.build.json(version/build_time/dist_hash,
# 见 tools/Write-BuildStamp.ps1),供 start.ps1 与 launcher 启动前比对两版是否同步;
# server-rs/build.rs 另把 KEDAI_DIST_HASH/KEDAI_BUILD_TIME 编进二进制,经 /api/health 暴露。

param(
    [switch]$Dev,
    [switch]$NoWeb,
    [switch]$Tauri,
    [switch]$WithPortable,
    [switch]$TestOnly,
    [switch]$SkipChecks,
    # 构建成功后清掉 target(回收数 GB 磁盘)。默认**不清**,以便下次增量编译。
    # 发布/交付前若要一个干净的全量构建,加本开关。
    [switch]$Clean,
    # 双二进制并行:server-rs(release)与 src-tauri(便携版)各用独立 target 目录,
    # 互不抢 cargo 锁,可同时链接。**默认关**:两条 LTO 链接并发会让峰值内存翻倍,
    # 本机 13.75 GB 在只剩 4~5 GB 空闲时必然换页,反而更慢。开之前先用
    # -ParallelMinFreeGB 与实际空闲内存对齐。
    [switch]$Parallel,
    # -Parallel 的内存护栏:空闲物理内存低于该值时直接拒绝,不做任何构建。
    [int]$ParallelMinFreeGB = 8,
    # 后端 cargo target 根(仅作用于 server-rs,不影响 src-tauri 便携版产物路径)。
    # 默认 server-rs\target。当该目录被安全软件拦截「新建可执行文件的执行」时
    # (build script exe 报 os error 5),用本参数把后端产物外置到白名单目录,例如:
    #   .\build.ps1 -RustTargetDir D:\kedai-build
    [string]$RustTargetDir,
    # 快速日常构建(兼容别名,2026-11-03 起已并入默认 release 档):
    # 自 [PROFILE-SPLIT] 起 release 档即 lto=false,本开关不再改变任何编译参数,
    # 仅为不破坏既有脚本/肌肉记忆而保留。真正的"更快"来自 profile 不再翻转指纹。
    [switch]$Fast,
    # 发布档:--profile dist(thin LTO),产物落 target\dist\。
    # 发版/归档/交付前使用;日常不需要。
    [switch]$Dist,
    # 独立 Web 服务端(dist\kedai-server.exe):默认不再编译(Windows 便携版自带内嵌后端),按需开启
    [switch]$Server,
    # 构建 Android Release APK(产物落 dist\android\)
    [switch]$Android,
    # 同时构建 Windows 便携版 + Android APK 双端发布包
    [switch]$All
)

$ErrorActionPreference = "Stop"
# [FAST-FLAGS-MOVED] $env:RUSTFLAGS 原在此设置;2026-10-31 移到门禁之后(见 [1/3] 之前)。
# 原因:门禁会继承该环境变量 ⇒ 与"单独跑 check-all"(无 RUSTFLAGS)形成两套编译指纹,
# 触发重编。实测:门禁稳态多花 51.1s(首次建第二套缓存时 95.3s)。
$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
. (Join-Path $Root "tools\Write-BuildStamp.ps1")

# 版本一致性断言:全仓自身版本号必须一致,任一漏改即构建失败。
# 覆盖 8 处声明(package.json / web/package.json / package-lock.json /
# server-rs|src-tauri|launcher 的 Cargo.toml / tauri.conf.json /
# AboutSection.vue 的 FALLBACK_VERSION 兜底常量)。
# 由 tools/bump-version.ps1 统一维护;此处只读校验,不代改。
function Assert-VersionConsistency {
    $declared = [ordered]@{}
    # 统一口径:取文件第一处 "version" 字段(与 tools/bump-version.ps1 同语义)。
    # 不用 ConvertFrom-Json:PS 5.1 解析 package-lock.json 会因依赖键名报错。
    function Get-JsonVersion([string]$rel) {
        $p = Join-Path $Root $rel
        if (-not (Test-Path $p)) { return "(缺失)" }
        $m = [regex]::Match([System.IO.File]::ReadAllText($p), '"version"\s*:\s*"([^"]*)"')
        if ($m.Success) { return $m.Groups[1].Value }
        return "(解析失败)"
    }
    function Get-TomlVersion([string]$rel) {
        $p = Join-Path $Root $rel
        if (-not (Test-Path $p)) { return "(缺失)" }
        $m = [regex]::Match([System.IO.File]::ReadAllText($p), '(?m)^version\s*=\s*"([^"]*)"')
        if ($m.Success) { return $m.Groups[1].Value }
        return "(解析失败)"
    }
    # 前端关于页的兜底版本常量(后端不可达时展示,会编进 web/dist 与 exe):
    # 与产品版本必须一致,漏改即 FAIL——历史上 0.3.0-A-beta → B-beta 就漏过这一处。
    function Get-AboutFallbackVersion([string]$rel) {
        $p = Join-Path $Root $rel
        if (-not (Test-Path $p)) { return "(缺失)" }
        $m = [regex]::Match([System.IO.File]::ReadAllText($p), "const FALLBACK_VERSION = '([^']*)'")
        if ($m.Success) { return $m.Groups[1].Value }
        return "(解析失败)"
    }
    $declared["package.json"] = Get-JsonVersion "package.json"
    $declared["web/package.json"] = Get-JsonVersion "web\package.json"
    $declared["package-lock.json"] = Get-JsonVersion "package-lock.json"
    $declared["server-rs/Cargo.toml"] = Get-TomlVersion "server-rs\Cargo.toml"
    $declared["src-tauri/Cargo.toml"] = Get-TomlVersion "src-tauri\Cargo.toml"
    $declared["launcher/Cargo.toml"] = Get-TomlVersion "launcher\Cargo.toml"
    $declared["src-tauri/tauri.conf.json"] = Get-JsonVersion "src-tauri\tauri.conf.json"
    $declared["UpdatesSection.vue(FALLBACK_VERSION)"] = Get-AboutFallbackVersion "web\src\components\settings\UpdatesSection.vue"

    $distinct = @($declared.Values | Select-Object -Unique)
    if ($distinct.Count -gt 1) {
        Write-Host "[FAIL] 版本号不一致,构建中止。请跑 npm run version:bump -- <x.y.z> 统一:" -ForegroundColor Red
        foreach ($k in $declared.Keys) {
            Write-Host ("       {0,-30} {1}" -f $k, $declared[$k]) -ForegroundColor Red
        }
        throw "版本号不一致(详见上列)"
    }
    Write-Host "版本一致性校验通过:$($distinct[0])(8 处声明)" -ForegroundColor DarkGray
}


if ($Dev -and $WithPortable) {
    throw "-Dev 与 -WithPortable 不能同时使用:便携版构建会清理 -Dev 需要保留的编译缓存"
}
if ($TestOnly -and $WithPortable) {
    throw "-TestOnly 与 -WithPortable 语义相反:双端同步已是默认行为,请去掉 -WithPortable"
}
if ($TestOnly -and $Dev) {
    throw "-TestOnly 与 -Dev 语义重叠:-Dev 本就只构建测试版,请去掉 -TestOnly"
}

# 2026-12-04 架构重构:默认只打 Windows 便携版(Kedai.exe),不再重复编独立 kedai-server.exe;
# 需要独立 Web 服务端加 -Server/-TestOnly;需要 Android APK 加 -Android;双端同打加 -All。
$BuildServer = $Dev -or $TestOnly -or $Server
$BuildAndroid = $Android -or $All
$BuildPortable = (-not $Dev) -and (-not $TestOnly) -and ((-not $Android) -or $All)

if ($Parallel -and (-not $BuildPortable -or -not $BuildServer)) {
    Write-Host "[提示] 仅单目标构建,-Parallel 已自动跳过" -ForegroundColor DarkGray
    $Parallel = $false
}

# 后端产物目录(仅 server-rs):优先级 -RustTargetDir 参数 > CARGO_TARGET_DIR 环境变量
# > 默认 server-rs\target。
#
# 为何需要:某些机器的安全软件会拦截「在 server-rs\target 下新建的可执行文件」的**执行**
# (实测 build.rs 编译出的 build-script-build.exe 报「拒绝访问 os error 5」;同目录下
# 复制进去的既有 exe 却能正常运行,说明不是目录权限问题,而是对新建 exe 的实时防护)。
# 此时用 -RustTargetDir 把后端产物外置到白名单目录即可正常构建。
#
# 注意:这里**只解析路径并显式传给 server-rs 的 cargo 命令(--target-dir)**,
# 不设置 CARGO_TARGET_DIR 环境变量——否则会一并作用于 src-tauri,使便携版产物
# 落到错误位置(build-portable.ps1 期望 src-tauri\target\release\kedai-portable.exe)。
$CargoTargetDir = if ($RustTargetDir) {
    if ([System.IO.Path]::IsPathRooted($RustTargetDir)) { $RustTargetDir }
    else { Join-Path $Root $RustTargetDir }
} elseif ($env:CARGO_TARGET_DIR) {
    if ([System.IO.Path]::IsPathRooted($env:CARGO_TARGET_DIR)) { $env:CARGO_TARGET_DIR }
    else { Join-Path $Root $env:CARGO_TARGET_DIR }
} else {
    "$Root\target"
}
$null = New-Item -ItemType Directory -Force -Path $CargoTargetDir -ErrorAction SilentlyContinue
if ($CargoTargetDir -ne "$Root\target") {
    Write-Host "[信息] Workspace 产物目录外置: $CargoTargetDir" -ForegroundColor DarkGray
}

# 统一清理 MSVC vcvars 环境变量(VCINSTALLDIR 等),避免与 check-all.ps1 / VS 终端交替跑时
# 触发 vswhom-sys / libsqlite3-sys / sqlite-vec / rquickjs-sys 指纹翻转导致 60s+ 级联全量重编
# (cc crate 在无 VCINSTALLDIR 时自动定位 MSVC,与普通终端直接 cargo build 指纹 100% 一致)。
foreach ($vcVar in @('VCINSTALLDIR', 'VCToolsInstallDir', 'VSINSTALLDIR', 'VisualStudioVersion')) {
    if (Test-Path "Env:\$vcVar") { Remove-Item "Env:\$vcVar" -ErrorAction SilentlyContinue }
}

# 产物占用让位:若开发时用 cargo run / start.ps1 起过 kedai-server,运行中的 exe 会让
# cargo 重新链接报「failed to remove file ... os error 5」(见 Write-BuildStamp.ps1 说明)。
# 编译前统一做一次改名让位,无需杀进程;门禁(check-all)与下面的 [2/3] 编译都受益。
Clear-KedaiLockedServerArtifacts -TargetDir $CargoTargetDir

# 0) 门禁:先跑测试与静态检查,失败即中止(避免先花十分钟构建才发现测试红)。
#    -Quick 跳过 check-all 内部的前端 vite build(下方 [1/3] 会再构建一次,避免重复)。
#    逃生开关 -SkipChecks 仅限本地应急;交付前必须补跑一次完整的 tools/check-all.ps1。
if (-not $SkipChecks) {
    Write-Host "[0/3] 门禁检查(check-all.ps1 -Quick) ..." -ForegroundColor Green
    # 把后端产物目录一并传给门禁,使 check-all 的 cargo fmt/clippy/test 与本次构建
    # 使用同一 target 根(否则外置产物时门禁会走默认 server-rs\target 而失败)。
    $checkArgs = @('-NoProfile', '-ExecutionPolicy', 'Bypass',
        '-File', (Join-Path $Root 'tools\check-all.ps1'), '-Quick')
    if ($CargoTargetDir -ne "$Root\target") {
        $checkArgs += @('-RustTargetDir', $CargoTargetDir)
    }
    & powershell @checkArgs
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[FAIL] 门禁未通过,构建中止(仅本地应急可加 -SkipChecks)" -ForegroundColor Red
        exit 1
    }
    Write-Host "[OK] 门禁通过" -ForegroundColor Green
} else {
    Write-Host "[0/3] 已跳过门禁检查(-SkipChecks);交付前请补跑完整 check-all" -ForegroundColor Yellow
}

Assert-VersionConsistency

Write-Host "========== Kedai Build ==========" -ForegroundColor Cyan

# 0) 编译档位解析(2026-11-03 起由 profile 承载,不再用 RUSTFLAGS)
#      日常 → --profile release  (lto=false)          → target\release\
#      发布 → --profile dist     (thin LTO, cgu=1)    → target\dist\
#      开发 → --profile dev                             → target\debug\
#    历史说明(勿回退):此前用 RUSTFLAGS="-C lto=off" 切日常/发布档,而 RUSTFLAGS 是
#    cargo 编译指纹的一部分——同一 crate 会在同一 target 下留 2~3 份 rlib,导致
#    每次切档都要把 314 个 crate 全量重编(实测 206s);若该 RUSTFLAGS 再被条件块
#    吞掉(2026-11-03 修掉的 -NoWeb bug),连日常构建都会退化成全量重编(297s)。
#    profile 方案让两档各有独立 target 子目录,切换零成本,且不污染 cargo run/门禁。
if ($Dev) {
    $CargoProfile = "dev"
} elseif ($Dist) {
    $CargoProfile = "dist"
} else {
    $CargoProfile = "release"
}
$ProfileDir = if ($Dev) { "$CargoTargetDir\debug" } else { "$CargoTargetDir\$CargoProfile" }
if ($Fast -and -not $Dev -and -not $Dist) {
    Write-Host "[快循环] -Fast 已并入默认 release 档(lto=false),本开关现为兼容别名" -ForegroundColor DarkGray
}
if ($Dist) {
    Write-Host "[发布档] --profile dist(thin LTO + codegen-units=1,产物在 target\dist)" -ForegroundColor Cyan
}
# 透传给 tools\build-portable.ps1 的档位参数(空数组 = 日常 release 档)
$distArg = if ($Dist) { @('-Dist') } else { @() }

# [WEB-HASH 2026-11-03] 前端源码内容哈希:未变则跳过 vite。
# 解决的问题:vite 每次构建都会清空并重写 web/dist 全部 88 个文件 ⇒ mtime 全变 ⇒
# server-rs/build.rs 的 rerun-if-changed=../web/dist 判定「前端变了」⇒ 整个
# kedai-server(12 万行)在两端各重编一次。实测:源码零改动的双端构建仍要 197.7s,
# 其中约 190s 是这两次纯属无辜的重编。
# 判据用「内容哈希」而非 mtime:vite 输出是确定性的,输入未变则产物逐字节相同,
# 跳过是安全的;hash 文件缺失(首次)或 dist 缺失时一律照常构建。
function Get-WebSourceHash {
    param([Parameter(Mandatory = $true)][string]$RootPath)

    $files = @()
    foreach ($sub in @("web\src", "web\public")) {
        $dir = Join-Path $RootPath $sub
        if (Test-Path $dir) {
            $files += Get-ChildItem -Path $dir -Recurse -File -ErrorAction SilentlyContinue
        }
    }
    foreach ($rel in @("web\index.html", "web\vite.config.ts", "web\tsconfig.json", "web\package.json", "package-lock.json")) {
        $p = Join-Path $RootPath $rel
        if (Test-Path $p) { $files += Get-Item -Path $p }
    }
    $sb = New-Object System.Text.StringBuilder
    foreach ($f in ($files | Sort-Object FullName)) {
        $rel = $f.FullName.Substring($RootPath.Length).Replace("\", "/")
        $h = (Get-FileHash -Algorithm SHA256 -Path $f.FullName).Hash
        [void]$sb.Append($rel).Append(":").Append($h).Append("`n")
    }
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $bytes = [System.Text.Encoding]::UTF8.GetBytes($sb.ToString())
        return ([BitConverter]::ToString($sha.ComputeHash($bytes))).Replace("-", "").ToLowerInvariant()
    } finally {
        $sha.Dispose()
    }
}

# 1) 前端构建
if (-not $NoWeb) {
    Write-Host "[1/3] 构建前端 (web/dist) ..." -ForegroundColor Green
    $webHashFile = "$Root\web\.build-src-hash"
    $webHash = Get-WebSourceHash -RootPath $Root
    $prevHash = if (Test-Path $webHashFile) { (Get-Content $webHashFile -Raw).Trim() } else { "" }
    if ($prevHash -eq $webHash -and (Test-Path "$Root\web\dist\index.html")) {
        Write-Host "[跳过] 前端源码未变($($webHash.Substring(0, 12))),复用现有 web/dist;后端不会因此重编" -ForegroundColor DarkGray
    } else {
    Push-Location $Root
    try {
        if (-not (Test-Path "$Root\package-lock.json")) {
            throw "缺少 package-lock.json,无法执行确定性构建。请先恢复 lockfile。"
        }
        if (-not (Test-Path "$Root\node_modules")) {
            throw "缺少前端依赖。构建脚本不会自动安装依赖,请先在项目根目录执行 npm ci。"
        }
        # vite 的 reporter 警告写 stderr,PS 5.1 会包成 NativeCommandError 中止脚本;
        # 与 cargo 同款处理:经 cmd 合并流(不附加 exit 语句,否则 %ERRORLEVEL% 在解析期
        # 恒为 0 会吞掉失败退出码),成败以退出码判断
        $ErrorActionPreference = "Continue"
        & $env:ComSpec /d /c "npm run build -w web 2>&1"
        $code = $LASTEXITCODE
        if ($code -ne 0) {
            throw "前端构建失败(exit=$code)"
        }
    } finally {
        $ErrorActionPreference = "Stop"
        Pop-Location
    }
    if (-not (Test-Path "$Root\web\dist\index.html")) {
        throw "前端构建失败:未生成 web/dist/index.html"
    }
    Set-Content -Path $webHashFile -Value $webHash -Encoding ASCII
    Write-Host "[OK] 前端构建完成(源码哈希 $($webHash.Substring(0, 12)))" -ForegroundColor Green
    }
}

# 2) 前端新鲜度检测(兜底):kedai-server 用 include_dir! 在编译期嵌入 web/dist,
#    build.rs 已声明 rerun-if-changed 让 cargo 自动感知;此处再加 mtime 检测,
#    防止旧 exe 残留导致增量编译复用旧前端。仅当 exe 已存在且比 dist 旧时,
#    清掉 kedai-server 的编译指纹强制重编(不会触发 500 个 crate 全量重编)。
if (-not $NoWeb) {
    $distIndex = "$Root\web\dist\index.html"
    $exeCheck = "$ProfileDir\kedai-server.exe"
    if ((Test-Path $distIndex) -and (Test-Path $exeCheck)) {
        $distTime = (Get-Item $distIndex).LastWriteTime
        $exeTime = (Get-Item $exeCheck).LastWriteTime
            # [CLEAN-REMOVED] 2026-10-31:删掉 cargo clean -p kedai-server。
            # 原因:① 它会连根删掉 release/incremental 缓存,使 [profile.release].incremental=true 失效;
            #       ② server-rs/build.rs 的 rerun-if-changed=../web/dist 已能精确感知前端变化
            #          (实测:改 web/dist 内容即触发重编),无需靠 clean 强制。
            Write-Host "[信息] 前端更新由 build.rs 的 rerun-if-changed 自动触发重编(不再 cargo clean)" -ForegroundColor DarkGray
    }
}

# 3) Rust 编译
# -Parallel:先把便携版(src-tauri,单独 target)丢到后台,再在前台编 server-rs,
# 两条 release 链接错峰重叠。失败信息从日志文件读回。
$parallelProc = $null
$parallelLog = Join-Path $env:TEMP "kedai-portable-parallel.log"
if ($Parallel) {
    $freeGB = [math]::Round((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1MB, 2)
    if ($freeGB -lt $ParallelMinFreeGB) {
        # PS 5.1 不允许把 + 放在行首续行,故拆成两条赋值。
        $parallelMsg = "-Parallel 需要至少 $ParallelMinFreeGB GB 空闲物理内存,当前只有 $freeGB GB;两条 LTO 链接并发会换页。"
        $parallelMsg += "关掉占内存的程序后重试,或直接去掉 -Parallel(串行)。"
        throw $parallelMsg
    }
    Write-Host "[并行] 便携版转入后台(空闲 $freeGB GB >= $ParallelMinFreeGB GB),前台先编后端 ..." -ForegroundColor Cyan
    $portableArgs = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', (Join-Path $Root 'tools\build-portable.ps1'), '-NoWeb')
    if (-not $Clean) { $portableArgs += '-KeepTarget' }
    if ($Dist) { $portableArgs += '-Dist' }
    $parallelProc = Start-Process -FilePath (Get-Command powershell).Source -ArgumentList $portableArgs -PassThru -WindowStyle Hidden -RedirectStandardOutput $parallelLog
    Write-Host "[并行] 便携版日志:$parallelLog" -ForegroundColor DarkGray
}

$exe = "$ProfileDir\kedai-server.exe"
if ($BuildServer) {
Write-Host "[2/3] 编译独立服务端 (kedai-server-bin) ..." -ForegroundColor Green
Push-Location $Root
try {
    $ErrorActionPreference = "Continue"
    if ($Dev) {
        & $env:ComSpec /d /c "cargo build --target-dir `"$CargoTargetDir`" --bin kedai-server 2>&1"
    } else {
        & $env:ComSpec /d /c "cargo build --profile $CargoProfile --target-dir `"$CargoTargetDir`" --bin kedai-server 2>&1"
    }
    $code = $LASTEXITCODE
    if ($code -ne 0) {
        throw "cargo 编译失败(exit=$code)"
    }
} finally {
    $ErrorActionPreference = "Stop"
    Pop-Location
}

if (-not (Test-Path $exe)) {
    throw "Rust 编译失败:未生成 $exe"
}
Write-Host "[OK] 后端编译完成: $exe" -ForegroundColor Green
} else {
    Write-Host "[2/3] 跳过独立 kedai-server.exe(默认只编 Windows 便携版;需要时加 -Server)" -ForegroundColor DarkGray
}

# 附加) Tauri NSIS 安装包(可选;-Tauri 时)
if ($Tauri) {
    Write-Host "[附加] 打包 Tauri 桌面应用(NSIS) ..." -ForegroundColor Green
    Push-Location $Root
    try {
        $ErrorActionPreference = "Continue"
        & $env:ComSpec /d /c "npx --no-install @tauri-apps/cli build 2>&1"
        $code = $LASTEXITCODE
        if ($code -ne 0) {
            throw "Tauri 打包失败(exit=$code),请先安装: npm install -D @tauri-apps/cli"
        }
    } finally {
        $ErrorActionPreference = "Stop"
        Pop-Location
    }
    $installer = Get-ChildItem "$CargoTargetDir\release\bundle\nsis\*.exe" -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($installer) {
        Write-Host "[OK] 安装程序: $($installer.FullName)" -ForegroundColor Green
        # 安装包位于 target 内,清理 target 前先复制到 dist\ 保留产物
        $BackupDir = Join-Path $Root "dist"
        New-Item -ItemType Directory -Force -Path $BackupDir | Out-Null
        Copy-Item $installer.FullName $BackupDir -Force
        Write-Host "[OK] 安装包已保留至: $(Join-Path $BackupDir $installer.Name)" -ForegroundColor Green
    } else {
        Write-Host "[提示] 未找到 NSIS 安装程序,请检查 src-tauri\target\release\bundle\nsis\" -ForegroundColor Yellow
    }
}

# 编译完成,清除编译产物目录(释放磁盘;下次构建全量重编,即约 500 个 crate)。
# - 生产构建(非 -Dev):先把 kedai-server.exe 复制到 dist\ 保留并写构建指纹 sidecar,
#   再删除整个 server-rs\target(含缓存与中间产物,回收数 GB 磁盘)。
# - -Tauri 且本次不构建便携版:额外删除整个 src-tauri\target(安装包已复制到 dist\);
#   本次要构建便携版时保留,交由 build-portable.ps1 复用缓存并统一清理。
# - -Dev(开发调试):保留,便于 cargo run 增量编译。
# 文件被占用时删除可能失败,仅警告不中止。
if (-not $Dev -and $BuildServer) {
    if (Test-Path $exe) {
        $distDir = Join-Path $Root "dist"
        New-Item -ItemType Directory -Force -Path $distDir | Out-Null
        $dest = Join-Path $distDir (Split-Path $exe -Leaf)
        try {
            Copy-Item $exe $dest -Force -ErrorAction Stop
        } catch [System.IO.IOException] {
            # 目标 exe 正在运行时 Windows 不允许覆盖,但允许改名:改名让位后新产物即可就位,
            # 旧进程继续跑旧代码不受影响,下次启动自动用新版
            $stale = "$dest.old"
            Move-Item $dest $stale -Force -ErrorAction Stop
            Copy-Item $exe $dest -Force -ErrorAction Stop
            Write-Host "[提示] 旧 $(Split-Path $exe -Leaf) 正在运行,已改名为 $(Split-Path $stale -Leaf) 让位;旧进程退出后可删除" -ForegroundColor Yellow
        }
        Write-Host "[保留] 已复制 $(Split-Path $exe -Leaf) 到 dist\" -ForegroundColor Green
        # 构建指纹 sidecar:start.ps1 / launcher 据此比对两版是否同步
        $stampPath = Write-KedaiBuildStamp -Root $Root -ExePath $dest
        Write-Host "[指纹] 已写出 $(Split-Path $stampPath -Leaf)" -ForegroundColor Green
    }
    # 清理产物释放磁盘(仅在 -Clean 时;默认保留缓存以便下次增量)。
    # 路径必须与实际产物目录一致(2026-09-13 批次 1 修正):外置时硬编码 server-rs\target
    # 会清理不到。**但外置目录可能与他人共用**(本机 D:\kedai-build 下还挂着 Android 构建的
    # junction 目标 android-app-build)——2026-09-13 实测踩坑:整删外置目录把 Android 构建目录
    # 一并删除,导致 APK 构建在 `app:mergeUniversalReleaseJniLibsFolders` 报「无法创建目录」。
    # 故:默认路径整删(整个 target 都是 cargo 的);外置目录只清 cargo 自己的 profile 子目录。
    if (-not $Clean) {
        Write-Host "[保留] 编译缓存留在 $CargoTargetDir(默认;要回收磁盘请加 -Clean)" -ForegroundColor DarkGray
    }
    if ($Clean -and $CargoTargetDir -eq "$Root\target") {
        if (Test-Path $CargoTargetDir) {
            try {
                Remove-Item -Recurse -Force $CargoTargetDir -ErrorAction Stop
                Write-Host "[清理] 已删除 $CargoTargetDir" -ForegroundColor Yellow
            } catch {
                Write-Host "[警告] 清理 $CargoTargetDir 失败: $($_.Exception.Message)" -ForegroundColor Yellow
            }
        }
    } elseif ($Clean) {
        foreach ($sub in @("debug", "release", "dist", "tmp", "CACHEDIR.TAG", ".rustc_info.json")) {
            $p = Join-Path $CargoTargetDir $sub
            if (Test-Path $p) {
                try {
                    Remove-Item -Recurse -Force $p -ErrorAction Stop
                    Write-Host "[清理] 已删除 $p" -ForegroundColor Yellow
                } catch {
                    Write-Host "[警告] 清理 $p 失败: $($_.Exception.Message)" -ForegroundColor Yellow
                }
            }
        }
        Write-Host "[提示] 外置产物目录只清 cargo 子目录,保留同目录下其它数据: $CargoTargetDir" -ForegroundColor DarkGray
    }
}
# 本次要构建便携版时保留 src-tauri\target,交由 build-portable.ps1 复用缓存并统一清理。
if ($Tauri -and -not $BuildPortable -and (Test-Path "$Root\src-tauri\target")) {
    try {
        Remove-Item -Recurse -Force "$Root\src-tauri\target" -ErrorAction Stop
        Write-Host "[清理] 已删除 $Root\src-tauri\target" -ForegroundColor Yellow
        # target 删除会让 Android 构建留下的 jniLibs .so 符号链接悬空(压缩/备份会报
        # 「系统找不到指定的路径」);派生文件,一并清理。
        Clear-KedaiDanglingJniLibs -Root $Root | Out-Null
    } catch {
        Write-Host "[警告] 清理 $Root\src-tauri\target 失败: $($_.Exception.Message)" -ForegroundColor Yellow
    }
}

# 4) 便携版构建(默认行为):复用刚产出的 web/dist 与 src-tauri\target 编译缓存,
#    由 build-portable.ps1 组装 dist\Kedai-portable、写 sidecar 并统一清理 src-tauri\target。
#    被调脚本失败会以终止错误传播,此处无需再判退出码。
if ($BuildPortable) {
    if ($parallelProc) {
        Write-Host "[3/3] 等待后台便携版构建收尾(-Parallel) ..." -ForegroundColor Green
        $parallelProc.WaitForExit()
        if ($parallelProc.ExitCode -ne 0) {
            if (Test-Path $parallelLog) { Get-Content $parallelLog -Tail 30 | ForEach-Object { Write-Host $_ } }
            throw "并行便携版构建失败(exit=$($parallelProc.ExitCode));日志:$parallelLog"
        }
        Get-Content $parallelLog -Tail 6 | ForEach-Object { Write-Host $_ -ForegroundColor DarkGray }
    } else {
        Write-Host "[3/3] 构建便携版 dist\MoriTavern-portable\MoriTavern.exe(与测试版同一份前端) ..." -ForegroundColor Green
        # 默认 -KeepTarget:便携版脚本收尾不再整删 target,下次构建走增量(-Clean 时才清)。
        # 使用哈希表 splatting 传入命名开关，避免数组 @distArg 被错误绑定到位置参数 $OutputDir（导致生成 .\- 怪目录）
        $portableParams = @{
            NoWeb      = $true
            KeepTarget = (-not $Clean)
            Dist       = [bool]$Dist
        }
        & "$Root\tools\build-portable.ps1" @portableParams
    }
}

# 5) 图形启动器与快捷方式(幂等):项目根 Kedai.exe 是双击正式入口(过期询问重建/
#    端口探测/数据迁移/进程存活确认,见 launcher/src/main.rs)。Kedai.lnk 必须指向它,
#    而不是 dist 里的裸便携版 exe——后者双击没有任何新鲜度校验,是版本漂移的入口。
if (-not $Dev) {
    $launcherExe = Join-Path $Root "Kedai.exe"
    $launcherBuilt = Join-Path $Root "launcher\target\release\Kedai.exe"

    $launcherSrcNewer = $true
    if (Test-Path $launcherBuilt) {
        $srcLatest = Get-ChildItem (Join-Path $Root "launcher\src") -Recurse -File -ErrorAction SilentlyContinue |
            Measure-Object -Property LastWriteTime -Maximum |
            Select-Object -ExpandProperty Maximum
        $launcherSrcNewer = ($null -ne $srcLatest -and $srcLatest -gt (Get-Item $launcherBuilt).LastWriteTime) -or
            ((Get-Item (Join-Path $Root "launcher\Cargo.toml")).LastWriteTime -gt (Get-Item $launcherBuilt).LastWriteTime)
    }
    if ($launcherSrcNewer) {
        Write-Host "[附加] 编译图形启动器(launcher,零依赖秒级) ..." -ForegroundColor Green
        Push-Location $Root
        try {
            $ErrorActionPreference = "Continue"
            & $env:ComSpec /d /c "cargo build --release --manifest-path `"$Root\launcher\Cargo.toml`" 2>&1"
            $code = $LASTEXITCODE
            if ($code -ne 0) { throw "launcher 编译失败(exit=$code)" }
        } finally {
            $ErrorActionPreference = "Stop"
            Pop-Location
        }
    }
    if ((Test-Path $launcherBuilt) -and ((-not (Test-Path $launcherExe)) -or
        ((Get-Item $launcherBuilt).LastWriteTime -gt (Get-Item $launcherExe).LastWriteTime))) {
        try {
            Copy-Item $launcherBuilt $launcherExe -Force -ErrorAction Stop
            Write-Host "[附加] 已更新项目根 Kedai.exe(图形启动器)" -ForegroundColor Green
        } catch [System.IO.IOException] {
            Write-Host "[警告] 项目根 Kedai.exe 正在运行,本次未能更新启动器;关闭后重跑构建即可" -ForegroundColor Yellow
        }
    }

    # 快捷方式:仅修正目标与工作目录,图标等其余字段保持不动;lnk 缺失时顺手创建
    $lnkPath = Join-Path $Root "Kedai.lnk"
    try {
        $wshell = New-Object -ComObject WScript.Shell
        $sc = $wshell.CreateShortcut($lnkPath)
        if (($sc.TargetPath -ne $launcherExe) -or ($sc.WorkingDirectory -ne $Root)) {
            $sc.TargetPath = $launcherExe
            $sc.WorkingDirectory = $Root
            if ([string]::IsNullOrEmpty($sc.IconLocation)) {
                $portableForIcon = Join-Path $Root "dist\MoriTavern-portable\MoriTavern.exe"
                if (Test-Path $portableForIcon) { $sc.IconLocation = "$portableForIcon,0" }
            }
            $sc.Save()
            Write-Host "[附加] Kedai.lnk 已指向图形启动器(双击自带过期检测)" -ForegroundColor Green
        }
    } catch {
        Write-Host "[警告] 更新 Kedai.lnk 失败: $($_.Exception.Message)" -ForegroundColor Yellow
    }
}

# 4B) Android APK 构建(-Android 或 -All, 默认单架构 aarch64 真机极速出包)
if ($BuildAndroid) {
    Write-Host "[Android] 构建 Android APK (aarch64) ..." -ForegroundColor Green
    $parentDir = Split-Path -Parent $Root
    if (-not $env:ANDROID_HOME) {
        $siblingSdk = Join-Path $parentDir "android-sdk"
        if (Test-Path $siblingSdk) { $env:ANDROID_HOME = $siblingSdk }
    }
    if ($env:ANDROID_HOME -and -not $env:ANDROID_SDK_ROOT) {
        $env:ANDROID_SDK_ROOT = $env:ANDROID_HOME
    }
    if (-not $env:NDK_HOME -and $env:ANDROID_HOME) {
        $ndkRoot = Join-Path $env:ANDROID_HOME "ndk"
        if (Test-Path $ndkRoot) {
            $latestNdk = Get-ChildItem $ndkRoot -Directory | Sort-Object Name -Descending | Select-Object -First 1
            if ($latestNdk) { $env:NDK_HOME = $latestNdk.FullName }
        }
    }
    if ($env:NDK_HOME -and -not $env:ANDROID_NDK_HOME) {
        $env:ANDROID_NDK_HOME = $env:NDK_HOME
    }
    if (-not $env:JAVA_HOME) {
        $javaCmd = Get-Command java -ErrorAction SilentlyContinue
        if ($javaCmd) {
            $env:JAVA_HOME = Split-Path -Parent (Split-Path -Parent $javaCmd.Source)
        }
    }
    if (-not $env:NODE_EXE) {
        $nodeCmd = Get-Command node -ErrorAction SilentlyContinue
        if ($nodeCmd) { $env:NODE_EXE = $nodeCmd.Source }
    }
    if (-not $env:LIBCLANG_PATH) {
        $siblingClang = Join-Path $parentDir "libclang"
        if (Test-Path (Join-Path $siblingClang "libclang.dll")) {
            $env:LIBCLANG_PATH = $siblingClang
        }
    }
    if ($env:NDK_HOME -and -not $env:BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android) {
        $prebuilt = Join-Path $env:NDK_HOME "toolchains\llvm\prebuilt\windows-x86_64"
        $clangVerDir = Get-ChildItem (Join-Path $prebuilt "lib\clang") -Directory -ErrorAction SilentlyContinue |
            Sort-Object Name -Descending | Select-Object -First 1
        if ($clangVerDir) {
            $p = $prebuilt.Replace('\', '/')
            $c = $clangVerDir.FullName.Replace('\', '/')
            $env:BINDGEN_EXTRA_CLANG_ARGS_aarch64_linux_android = "-isystem $p/sysroot/usr/include/aarch64-linux-android -isystem $p/sysroot/usr/include -isystem $c/include"
        }
    }
    if (-not $env:LIBCLANG_PATH) {
        Write-Host "[警告] 未找到 libclang.dll(预期位于 $parentDir\libclang\libclang.dll 或 LIBCLANG_PATH),rquickjs Android bindgen 可能会失败" -ForegroundColor Yellow
    } else {
        Write-Host "[Android] SDK=$($env:ANDROID_HOME) | NDK=$(Split-Path $env:NDK_HOME -Leaf) | LIBCLANG=$($env:LIBCLANG_PATH)" -ForegroundColor DarkGray
    }
    Push-Location $Root
    try {
        $ErrorActionPreference = "Continue"
        & $env:ComSpec /d /c "npx --no-install @tauri-apps/cli android build --apk --target aarch64 2>&1"
        $code = $LASTEXITCODE
        if ($code -ne 0) { throw "Android APK 构建失败(exit=$code)" }
    } finally {
        $ErrorActionPreference = "Stop"
        Pop-Location
    }
    $apkOutDir = Join-Path $Root "dist\android"
    New-Item -ItemType Directory -Force -Path $apkOutDir | Out-Null
    $apks = Get-ChildItem (Join-Path $Root "src-tauri\gen\android\app\build\outputs\apk") -Recurse -Filter "*.apk" -ErrorAction SilentlyContinue
    foreach ($apk in $apks) {
        Copy-Item $apk.FullName $apkOutDir -Force
        Write-Host "[OK] Android APK: $(Join-Path $apkOutDir $apk.Name)" -ForegroundColor Green
    }
}

Write-Host "==================================" -ForegroundColor Cyan
if ($Dev) {
    Write-Host "启动方式: $exe"
} elseif ($BuildServer) {
    Write-Host "独立服务: $Root\dist\kedai-server.exe"
}
if ($Tauri) { Write-Host "桌面安装包: $Root\dist\" -ForegroundColor Green }
if ($BuildAndroid) { Write-Host "Android APK: $Root\dist\android\" -ForegroundColor Green }

if ($BuildPortable) {
    Write-Host "便携版: $Root\dist\MoriTavern-portable\MoriTavern.exe" -ForegroundColor Green
    $hPort = Read-KedaiDistHash -ExePath (Join-Path $Root "dist\MoriTavern-portable\MoriTavern.exe")
    if ($BuildServer) {
        $hTest = Read-KedaiDistHash -ExePath (Join-Path $Root "dist\kedai-server.exe")
        if ($hTest -and $hPort -and ($hTest -eq $hPort)) {
            Write-Host "[同步] 独立服务与便携版指纹一致(dist_hash=$($hTest.Substring(0,12))…)" -ForegroundColor Green
        } else {
            Write-Host "[严重] 两端指纹不一致或缺失(server=$hTest portable=$hPort),请立即重跑 .\build.ps1 -Server" -ForegroundColor Red
        }
    } elseif ($hPort) {
        Write-Host "[指纹] 便携版 dist_hash=$($hPort.Substring(0,12))…" -ForegroundColor Green
    }
} elseif ($TestOnly) {
    Write-Host "[警告] 本次为 -TestOnly 单端构建:便携版 dist\MoriTavern-portable\MoriTavern.exe 未更新。" -ForegroundColor Yellow
}
