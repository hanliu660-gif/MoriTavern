# check-all.ps1 — 本地 CI 一键检查:后端 fmt/clippy/test + 前端 typecheck/test/build
# 用法: npm run check  |  或 powershell -NoProfile -ExecutionPolicy Bypass -File tools/check-all.ps1
# 参数: -SkipRust 跳过后端编译; -SkipWeb 跳过前端编译; -Quick 只跑 test 不跑 build;
#       -Bundle 即便在 -Quick 下也运行体积两段(web: vite build + bundle budget):
#       pre-push 用「-Quick -Bundle」兜住体积退化(FE-10);build.ps1 的 -Quick 不带它,
#       以避开与 [1/3] 的重复构建。
#       **注意(GATE-1,2026-10-06)**:文档两段(docs: check-docs / docs: check-doc-claims)
#       与审计段一样**不受 -SkipWeb/-SkipRust 影响**,只有 -AuditOnly 会跳过;
#       `-SkipWeb` 不再能制造「口径全绿」的假信号。
#       -AuditOnly 只跑审计段(两把 Cargo.lock + npm 生产依赖)+ 跳过文档段与全部编译/测试/构建;
#       -StrictTypecheck 历史保留参数(2026-09-08 起 typecheck 已是硬门禁,此开关无差异)
#       -StrictAudit 历史保留参数(2026-09-13 起 cargo audit 已是硬门禁,此开关无差异)
#       -LooseAudit 把 cargo audit 降回警告档(仅在 advisory DB 不可用等特殊场景临时使用)
#       -Perf 追加性能门禁(需 Kedai 服务已在运行;见文件末尾「性能门禁」段)
#       **-StaticOnly(2026-11-01 CI 提效批)**:只跑「与编译产物无关」的全部检查——
#       文档三段 + 12 段纯 Node 静态检查(契约/架构/计数/两个 ratchet/css/标点/日志摘要)+
#       审计两段;跳过 fmt/clippy/cargo test 与前端 eslint/typecheck/vitest/vite build。
#       给 CI 的 main 轻量档用(.github/workflows/ci.yml 的 check-main)。
#       **与 -SkipWeb 的区别**:-SkipWeb 会连带跳过那 12 段静态检查(它们历史上与前端
#       归在同一块),对「PR 已验过编译、main 只想复核静态口径」的场景来说太弱。
#       -StaticOnly 不改变 -SkipWeb/-SkipRust 的任何既有语义,只在它们之上多一个挡位。
#
# 审计段(独立安全门禁,与 -SkipRust/-SkipWeb 解耦;批次 6.1 升级):
#   - cargo audit 覆盖**两把锁**:server-rs/Cargo.lock + src-tauri/Cargo.lock(此前只扫前者)。
#     无法本地修复的 unmaintained 告警在 .cargo/audit.toml 逐条 ignore(附理由与复审时机);
#     真实漏洞/未忽略告警出现即 FAIL。
#   - npm audit --omit=dev 复核为 0 告警,由警告档提升为硬门禁;离线自动降 WARN。
param(
    [switch]$SkipRust,
    [switch]$SkipWeb,
    [switch]$Quick,
    # FE-10(2026-10-06):pre-push 走 -Quick -Bundle,把「体积预算」纳入推送前路径。
    # 体积段 fail-closed 且消费 web/dist,故必须与 vite build 成对运行(先构建后判定)。
    [switch]$Bundle,
    [switch]$AuditOnly,
    # CI 的 main 轻量档(2026-11-01 CI 提效批):只跑与编译产物无关的静态检查 + 审计。
    # 与 -SkipWeb 的差别见文件头参数说明。
    [switch]$StaticOnly,
    [switch]$StrictTypecheck,
    [switch]$StrictAudit,
    [switch]$LooseAudit,
    # 性能门禁(2026-09-14 新增,默认关闭):需 Kedai 服务已在 $PerfBase 运行。
    # 打开后跑 tools/perf-baseline.mjs,按「p95 <= 基线 × 倍数 且 errors==0」判定。
    [switch]$Perf,
    [string]$PerfBase = 'http://127.0.0.1:3001',
    [double]$PerfFactor = 1.25,
    # 后端 cargo target 根(见 MAINTENANCE.md §10 条目 22:某些机器上安全软件拦截
    # server-rs\target 下新建 exe 的执行)。留空则用 CARGO_TARGET_DIR 环境变量或默认路径。
    [string]$RustTargetDir
)
$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot
$results = @()

# 占用让位助手(见 Write-BuildStamp.ps1):开发时 cargo run / start.ps1 起的 mori-server
# 会锁住 target 下的产物,cargo 重新链接时报「failed to remove file ... os error 5」,
# 门禁会误报成权限/杀软问题并中止。编译前统一改名让位,无需杀进程。
. (Join-Path $root "tools\Write-BuildStamp.ps1")

# 解析后端产物目录:参数 > 环境变量 > 默认;统一经 $env:CARGO_TARGET_DIR 传给 cargo,
# 使 fmt/clippy/test 三处口径一致(显式导出后子进程与后续路径检查都据此走)。
if ($RustTargetDir) {
    $env:CARGO_TARGET_DIR = if ([System.IO.Path]::IsPathRooted($RustTargetDir)) { $RustTargetDir }
                            else { Join-Path $root $RustTargetDir }
}

# ---- 环境准备:MSVC vcvars64 + cargo 路径 ----
$vcvars = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
if (-not (Test-Path $vcvars)) {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path $vswhere) {
        $vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
        if ($vsPath) { $vcvars = Join-Path $vsPath 'VC\Auxiliary\Build\vcvars64.bat' }
    }
}
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
$hasCargo = [bool](Get-Command cargo -ErrorAction SilentlyContinue) -or (Test-Path (Join-Path $cargoBin 'cargo.exe'))
$cargoNextestExe = Join-Path $cargoBin 'cargo-nextest.exe'
$hasNextest = [bool](Get-Command cargo-nextest -ErrorAction SilentlyContinue) -or (Test-Path $cargoNextestExe)
if ($hasNextest) {
    Write-Host '[信息] 检测到 cargo-nextest,后端测试将用 nextest(跨二进制并行)' -ForegroundColor DarkGray
}

# 把 vcvars64 设置的环境变量一次性导入当前 PowerShell 进程
# (不再每层 cmd /c 嵌套——PS5.1 原生命令引号传递不可靠,曾导致 clippy 误用 Git 的 link.exe)
function Import-VcVars([string]$VcvarsPath) {
    $setOut = cmd /c "`"$VcvarsPath`" >nul 2>&1 && set"
    foreach ($line in $setOut) {
        $i = $line.IndexOf('=')
        if ($i -gt 0) {
            Set-Item -Path ("Env:\" + $line.Substring(0, $i)) -Value $line.Substring($i + 1)
        }
    }
}

function Invoke-Stage([string]$Name, [scriptblock]$Body) {
    Write-Host "`n===== $Name =====" -ForegroundColor Cyan
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    & $Body
    $code = $LASTEXITCODE
    $sw.Stop()
    if ($code -ne 0) {
        Write-Host "[FAIL] $Name (exit=$code, 耗时 $([math]::Round($sw.Elapsed.TotalSeconds,1))s)" -ForegroundColor Red
        $script:results += [pscustomobject]@{ Stage = $Name; Result = 'FAIL'; Seconds = [math]::Round($sw.Elapsed.TotalSeconds,1) }
        Write-Host "`n===== 汇总: $Name 失败,后续阶段跳过 =====" -ForegroundColor Red
        $results | Format-Table -AutoSize
        exit 1
    }
    Write-Host "[ OK ] $Name (耗时 $([math]::Round($sw.Elapsed.TotalSeconds,1))s)" -ForegroundColor Green
    $script:results += [pscustomobject]@{ Stage = $Name; Result = 'OK'; Seconds = [math]::Round($sw.Elapsed.TotalSeconds,1) }
}

# ===== 第 1 段:秒级结构/口径检查(纯 Node 零依赖,合计 < 3s)=====
# 2026-10-30 提效批(阶段顺序):此前顺序是「后端编译测试 → 审计 → 文档 → 前端」,
# 最长的一步(全量 cargo test,约 21 分钟)排在 0.1s 的文档检查**之前**。实测出现过
# 跑满 1288s 后,被 0.3s 的 `docs: check-docs` 判死、整轮作废的浪费(见
# db7ui-evidence/check-full.log)。现改为按「越便宜越先跑」排序:所有秒级检查前置,
# 失败在 3 秒内暴露;cargo test 排到倒数第二(仅早于前端构建)。
# 语义不变:文档两段仍只由 -AuditOnly 跳过,不受 -SkipWeb/-SkipRust 影响(GATE-1)。
if (-not $AuditOnly) {
    Push-Location $root
    try {
        Invoke-Stage 'docs: check-docs' { node tools/check-docs.mjs }
        # 文档口径检查(2026-09-26 起,硬门禁):把「由代码/脚本派生」的计数(表数、ensure_* 个数、
        # check-contract 映射组数与镜像表行数、check-arch 规则字母与两个 ratchet 基线、
        # SseEvent/TaskEventKind 变体数、check-all 阶段数)与文档字面逐条比对——这批事实
        # 原先散在多份文档各写一个数、且不在任何门禁内(count-tests 只管测试数字)。
        # 历史层(「原文 + 变更标注」体例)保留旧值不判失配。
        Invoke-Stage 'docs: check-doc-claims' { node tools/check-doc-claims.mjs }
        # 新手教程防漂移机检(2026-10-10 TUTSYNC OB-12,硬门禁):教程步骤表的跳转落点、
        # 引用的界面真实名、退役入口叫法、关于页速览覆盖与步数派生,逐条与真实界面对比。
        # 放在文档口径段而不是 web 段:它校验的是「内容与界面一致性」这类口径事实,
        # 与 GATE-1 的教训同理——不该被 -SkipWeb 跳过(纯后端批次同样可能改改名/删入口而忘改教程)。
        Invoke-Stage 'docs: check-tutorial' { node tools/check-tutorial.mjs }
        # 酒馆兼容知识库校验(本机专属硬门禁):schema/ID/双向索引/evidence 行号/上游源码红线
        Invoke-Stage 'docs: check-kb' { node tools/check-kb.mjs }
    } finally { Pop-Location }
}

# 静态结构检查(纯 Node,零依赖,均 < 1s):锁漂移 / 契约 / 设置对拍 / 分层 / 体积
# ratchet / 类型逃逸 ratchet / 零测试 ratchet / 样式纪律。全部与编译产物无关。
#
# 跳过条件 = 「-SkipWeb 或 -AuditOnly」且「不是 -StaticOnly」(2026-11-01 CI 提效批)。
# 历史语义(-SkipWeb 连带跳过本段,见 MAINTENANCE.md 的开关说明)保持不动——改它
# 会动到 pre-push / build.ps1 / 文档既有口径,与本批「只加速 CI」的目标不符。
# -StaticOnly 是**显式要求跑静态段**的挡位:它优先于 -SkipWeb,供 CI 的 main 轻量档
# 使用(那一档要跳过编译、但必须保留全部静态口径)。
if ($StaticOnly -or (-not $SkipWeb -and -not $AuditOnly)) {
    Push-Location $root
    try {
        # 双 Cargo.lock 漂移:src-tauri 以 path 内嵌 server-rs,构建便携版时 cargo 忽略
        # server-rs/Cargo.lock 并重新解析依赖树 —— 同一后端源码在两版产物中可能编译出
        # 不同版本依赖(静默,跨 lock 不报 links 冲突)。2026-09-13 批次 1 起 0 漂移为基线,
        # 新增漂移即 FAIL;不可避免的历史例外登记在 tools/lock-sync-baseline.json。
        Invoke-Stage 'deps: check-lock-sync'    { node tools/check-lock-sync.mjs }
        # 契约快照:手写 TS 类型与 Rust 后端字段集合比对(漂移即 FAIL,纯 Node 零依赖)
        Invoke-Stage 'contract: check-contract' { node tools/check-contract.mjs }
        # 设置字段对拍(C-2B):PUT 请求体 / GET 投影 / 连接元素三组字段集合。
        # `RuntimeSettingsPatch` 是派生类型,本脚本按同一派生规则重算后与 Rust 对拍;
        # GET 侧比对 `settings_json()` 的手工投影键(只比结构体会漏掉「加了字段忘投影」)。
        Invoke-Stage 'contract: check-settings-parity' { node tools/check-settings-parity.mjs }
        # 架构护栏自测:check-arch 的检测逻辑(v-model / 动态 import / arch-allow)
        # 用 fixture 覆盖。门禁脚本自身也要有回归网——2026-10-24 审计实测曾出现
        # 只认 `store.x =` 与静态 from 的假阴性。
        Invoke-Stage 'arch: check-arch self-test' { node --test tools/check-arch.test.mjs }
        # 日志摘要自测(2026-11-07):保护失败识别、重叠窗口合并、退出码和 BOM 解码。
        # 文本/JSON/头尾回退统一限字节，预算截断必须保留数量与回读位置。
        # 离线检查打包版本、扩展协议、桥接边界与日志摘要。全部使用合成资料。
        Invoke-Stage 'tools: version, SDK, bridge and logdigest tests' {
            node --test tools/logdigest.test.mjs tools/perf-baseline.test.mjs tools/mori-version.test.mjs tools/select-android-apk.test.mjs tools/mori-sdk.test.mjs tools/mori-bridge.test.mjs
        }
        # 架构护栏:前端 store 循环依赖(A) + 组件直改 state(B) + 后端分层规则 C/D/E/G
        # + EJS 能力面冻结(H) + 代际归属 I + 跨代依赖方向 J(2026-09-14 新增)。
        # 全部规则均为硬门禁:违规即 exit 1;C/D/E 已于 2026-09-13 清零,
        # G/H 为 ratchet(只降不升),I/J 以 tools/arch-layers.json 为 SSOT。
        Invoke-Stage 'arch: check-arch'         { node tools/check-arch.mjs }
        # 超千行文件 ratchet(C-2E,2026-10-25):基线 30 个非测试源文件,只降不升;
        # 基线外新文件越过 1000 行即 FAIL。先止增,再按 C-2 分批拆(目标 ≤6 未变)。
        Invoke-Stage 'arch: check-file-size'   { node tools/check-file-size.mjs }
        # 测试数自动统计:与 MAINTENANCE.md 记录比对。
        # 2026-09-14 起为**硬门禁**(此前为警告档):MAINTENANCE.md 是「数字唯一真值源」,
        # 历史教训是同一数字在 5 份文档并存(923/697、975/733、977/745、971/763、1017/768),
        # 根因就是多处手抄且无人守护。新增测试后请跑 `npm run count:tests` 并同步该文档。
        Invoke-Stage 'count: tests' { node tools/count-tests.mjs --check }
        # 前端类型逃逸 ratchet:as never / as unknown as / 非空断言 / any 只降不升
        # (纯 Node 零依赖,与 check-arch/check-contract 同风格;基线见脚本内 BASELINE)
        Invoke-Stage 'web: type-ratchet'        { node tools/check-frontend-lint.mjs }
        # 零测试文件 ratchet(2026-10-06 FE-11 新增,FRONTEND-REPORT §七第 9 条的零依赖
        # 替代方案——覆盖率工具链因本机网络拉不到新依赖而不可用):新增源码文件若没有任何
        # 测试 import 引用即 FAIL;基线为显式清单(只减不增),见脚本头注释与 BASELINE。
        Invoke-Stage 'web: test-ratchet'        { node tools/check-test-ratchet.mjs }
        # 样式纪律 ratchet(2026-10-02 UIP-8 新增;FRONTEND-REPORT §七第 10 条 / FE-12 落点):
        # 全局域(style.css + styles/*.css)逐文件行数与 !important 只降不升 + 组件 scoped
        # !important 合计 + animation/transition 裸时长归零(动效令牌 --dur-*/--stagger-step)。
        Invoke-Stage 'web: css-discipline'      { node tools/check-css-discipline.mjs }
        # 模板文案标点纪律(2026-10-31 UIVIS-3/UI-B4 新增):`.vue` 的 <template> 内、
        # 标签外、{{ }} 之外的文本节点里,汉字后不得跟半角 , ; : ? !(基线 = 0)。
        # 与 css-discipline 同族:都是「一次清零 + 防回流」的排版纪律,秒级、零依赖。
        Invoke-Stage 'web: text-punct'          { node tools/check-text-punct.mjs }
        # 主题令牌同源校验(本机专属硬门禁):darkTokens.ts ↔ tokens.css 与 palettes.ts ↔ palettes.css
        Invoke-Stage 'web: tokens-sync'         { node tools/generate-tokens.mjs --check }
    } finally { Pop-Location }
}

# ===== 第 2 段:后端环境就绪(一次导入,供下方 fmt/clippy/test 共用)=====
# 原实现把 Import-VcVars 放在单一后端块内;阶段拆成两处后必须提前到此处,
# 否则第二个块拿不到 MSVC 环境(clippy 会误用 Git 的 link.exe)。
$rustReady = $false
$cargoTargetArgs = @()
if (-not $SkipRust -and -not $AuditOnly -and -not $StaticOnly) {
    if (-not $hasCargo) { Write-Host '未找到 cargo(也不在 ~\.cargo\bin),跳过后端;请先安装 Rust 工具链' -ForegroundColor Yellow }
    elseif (-not (Test-Path $vcvars)) { Write-Host "未找到 vcvars64.bat,跳过后端;请安装 VS BuildTools(MSVC)" -ForegroundColor Yellow }
    else {
        Import-VcVars $vcvars
        if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { $env:PATH = "$cargoBin;$env:PATH" }
        # 后端产物目录:默认 server-rs\target;若外部已设 CARGO_TARGET_DIR 则用其值
        # (某些机器上安全软件会拦截 server-rs\target 下**新建 exe** 的执行,报
        #  os error 5,需把产物外置。详见 MAINTENANCE.md §10 条目 22)。
        # 这里显式把变量导出给本轮 cargo 调用,并让 grep/路径类检查一致。
        $cargoTargetArgs = if ($env:CARGO_TARGET_DIR) { @('--target-dir', $env:CARGO_TARGET_DIR) } else { @() }
        if ($env:CARGO_TARGET_DIR) { Write-Host "[信息] 后端产物目录外置: $env:CARGO_TARGET_DIR" -ForegroundColor DarkGray }
        # 编译前让位:运行中的 mori-server 会锁住产物,导致 cargo 链接失败(os error 5)
        $serverTargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root "target" }
        Clear-KedaiLockedServerArtifacts -TargetDir $serverTargetDir
        $rustReady = $true
    }
}

# ===== 第 3 段:后端静态编译检查(fmt + clippy;统一根 Workspace)=====
if ($rustReady) {
    Push-Location $root
    try {
        Invoke-Stage 'cargo fmt --check'        {
            cargo fmt --all --check
            if ($LASTEXITCODE -eq 0) { cargo fmt --check --manifest-path "$root\launcher\Cargo.toml" }
        }
        Invoke-Stage 'cargo clippy'             {
            cargo clippy --workspace --exclude mori-desktop --all-targets @cargoTargetArgs -- -D warnings
            if ($LASTEXITCODE -eq 0) { cargo clippy --manifest-path "$root\launcher\Cargo.toml" --all-targets -- -D warnings }
        }
    } finally { Pop-Location }
}

# ---- 审计段(独立安全门禁,与 -SkipRust/-SkipWeb 解耦)----
# 2026-09-13 批次 6.1:cargo audit 由「只扫 server-rs」升级为双锁覆盖
# (server-rs/Cargo.lock + src-tauri/Cargo.lock,后者含 Tauri 桌面壳完整依赖树)。
# 无法本地修复的 unmaintained 告警列在 .cargo/audit.toml(逐条附理由与复审时机);
# 真实漏洞或未忽略告警出现时该锁 FAIL。
if ($AuditOnly) { Write-Host "`n##### 审计档:-AuditOnly(跳过编译/测试/构建)#####" -ForegroundColor DarkCyan }

# 对单把锁跑 cargo audit;返回 'ok' | 'warn'(无法拉 DB/离线,跳过) | 'fail'。
# 判定 fail-closed:仅当明确是 advisory DB / 索引拉取失败时才降 WARN。
function Invoke-CargoAuditLock {
    param([string]$Label, [string]$LockPath, [bool]$Loose)
    Write-Host "`n--- cargo audit: $Label ($LockPath) ---" -ForegroundColor Cyan
    # --no-yanked:yank 状态不是漏洞信号,且冷索引下该检查会大量超时刷屏(不影响漏洞判定)。
    $out = (cargo audit -f $LockPath --no-yanked 2>&1 | Out-String)
    if ($LASTEXITCODE -eq 0) {
        Write-Host "[ OK ] $Label 无已知漏洞" -ForegroundColor Green
        # exit 0 仍可能带 allowed warning(如 glib 的 unsound,无 CVE、无修复版本,
        # 不属 unmaintained 故未列入 .cargo/audit.toml)。打印出来保持透明,不拦截。
        if ($out -match 'allowed warning') {
            Write-Host (($out.Trim() -split "`n" | Where-Object { $_ -match 'Crate:|Version:|Warning:|Title:|ID:' }) -join "`n") -ForegroundColor DarkYellow
            Write-Host "[提示] $Label 存在未拦截的信息类告警(见上;非 CVE,评估后如需处理请登记 .cargo/audit.toml 或升级依赖)" -ForegroundColor DarkYellow
        }
        return 'ok'
    }
    if ($Loose) {
        Write-Host (($out.Trim() -split "`n" | Select-Object -Last 8) -join "`n") -ForegroundColor Yellow
        Write-Host "[WARN] $Label 审计未通过(警告档,-LooseAudit)" -ForegroundColor Yellow
        return 'warn'
    }
    if ($out -match '(failed to fetch|failed to load|failed to update|unable to fetch|could not be fetched|could not be loaded|resolve host|timed out|network|TLS|connection refused|ENOTFOUND)') {
        Write-Host "[WARN] $Label 无法拉取 advisory DB(离线/镜像不可达?),跳过该锁硬门禁" -ForegroundColor Yellow
        Write-Host (($out.Trim() -split "`n" | Select-Object -Last 3) -join ' ') -ForegroundColor DarkGray
        return 'warn'
    }
    Write-Host $out
    Write-Host "[FAIL] $Label 发现依赖漏洞或未忽略告警(硬门禁;评估修复后重跑,或 -LooseAudit 临时降档)" -ForegroundColor Red
    return 'fail'
}

Write-Host "`n===== cargo audit(硬门禁,统一根 Cargo.lock)=====" -ForegroundColor Cyan
# cargo-audit 可能未加入 PATH(-AuditOnly 时不会走上面的 Import-VcVars 分支),按需补 ~\.cargo\bin
if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -and (Test-Path (Join-Path $cargoBin 'cargo.exe'))) { $env:PATH = "$cargoBin;$env:PATH" }
if (Get-Command cargo-audit -ErrorAction SilentlyContinue) {
    $auditFail = $false
    $auditLocks = @(
        @{ Label = 'workspace'; Lock = 'Cargo.lock' }
    )
    # 从仓库根运行:cargo-audit 由当前目录向上查找 .cargo/audit.toml,确保两把锁共用同一 ignore 配置。
    Push-Location $root
    try {
        foreach ($lk in $auditLocks) {
            if (-not (Test-Path (Join-Path $root $lk.Lock))) {
                Write-Host "[WARN] 未找到 $($lk.Lock),跳过该锁" -ForegroundColor Yellow
                continue
            }
            if ((Invoke-CargoAuditLock $lk.Label $lk.Lock $LooseAudit.IsPresent) -eq 'fail') { $auditFail = $true }
        }
    } finally { Pop-Location }
    if ($auditFail) {
        Write-Host "`n===== 汇总: cargo audit 失败,后续阶段跳过 =====" -ForegroundColor Red
        exit 1
    }
} else {
    Write-Host '未安装 cargo-audit,跳过(安装:cargo install cargo-audit --locked)' -ForegroundColor Yellow
}

# npm 生产依赖审计:批次 1 接入(警告档),批次 6.1 复核 --omit=dev 为 0 告警后**提升为硬门禁**。
# 离线(拉不到 registry)时降 WARN,避免断网误拦;真漏洞输出无「离线」特征,仍按 FAIL 处理。
# 漏洞输出两种形态都要按 FAIL 处理(2026-10-06 实测):旧版 npm 是「found N vulnerabilities」,
# 新版是「N high severity vulnerabilities」(**无 found 字样**)——只认旧形态会把真漏洞误报成
# 「异常退出」,排查方向被引偏(2026-10-05 批次收口时 vue/source-map-js 两条 high 即此形态)。
Write-Host "`n===== npm audit(生产依赖,硬门禁)=====" -ForegroundColor Cyan
$npmAuditOut = (npm audit --omit=dev 2>&1 | Out-String)
if ($LASTEXITCODE -eq 0) {
    Write-Host '[ OK ] npm audit 无生产依赖漏洞' -ForegroundColor Green
} elseif ($npmAuditOut -match 'found\s+(\d+)\s+vulnerabilit' -or $npmAuditOut -match '(\d+)\s+(?:low|moderate|high|critical)\s+severity vulnerabilit') {
    Write-Host ($npmAuditOut.Trim() -split "`n" | Select-Object -Last 8 | Out-String).Trim() -ForegroundColor Yellow
    Write-Host '[FAIL] npm audit 报告生产依赖漏洞(硬门禁;评估修复,勿裸升依赖)' -ForegroundColor Red
    exit 1
} elseif ($npmAuditOut -match 'ENOTFOUND|ECONNREFUSED|ETIMEDOUT|EAI_AGAIN|network|registry|audit endpoint|request to') {
    Write-Host '[WARN] npm audit 无法访问 registry(离线?),跳过硬门禁' -ForegroundColor Yellow
} else {
    Write-Host ($npmAuditOut.Trim() -split "`n" | Select-Object -Last 8 | Out-String).Trim() -ForegroundColor Yellow
    Write-Host '[FAIL] npm audit 异常退出(非漏洞输出,也非离线;请人工核查)' -ForegroundColor Red
    exit 1
}

# ===== 第 4 & 5 段并发编排:Rust 全量测试与前端验证泳道并行(墙钟直接省掉整段前端时间)=====
$runWebLane = (-not $SkipWeb -and -not $AuditOnly -and -not $StaticOnly)
$webDoBuild = (-not $Quick -or $Bundle)
$webJob = $null
$webJobLog = $null
$webJobResultFile = $null

if ($rustReady -and $runWebLane) {
    $webJobId = [guid]::NewGuid().ToString('N').Substring(0, 8)
    $webJobLog = Join-Path $env:TEMP "kedai-web-lane-$webJobId.log"
    $webJobResultFile = Join-Path $env:TEMP "kedai-web-lane-$webJobId.json"
    Write-Host "`n[并发] 启动前端验证泳道与后端测试并行执行 ..." -ForegroundColor Cyan
    $webScript = @"
`$ErrorActionPreference = 'Continue'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
`$OutputEncoding = [System.Text.Encoding]::UTF8
Set-Location '$root'
`$res = @{}
function Run-Step([string]`$name, [scriptblock]`$cmd) {
    `$t0 = Get-Date
    `$out = (& `$cmd 2>&1 | Out-String)
    `$code = `$LASTEXITCODE
    `$sec = [math]::Round(((Get-Date) - `$t0).TotalSeconds, 2)
    `$res[`$name] = @{ code = `$code; sec = `$sec; out = `$out }
    return (`$code -eq 0)
}
if (Run-Step 'eslint' { npm run lint -w web }) {
    if (Run-Step 'typecheck' { npm run typecheck -w web }) {
        if (Run-Step 'vitest' { npm test -w web }) {
            if ('$webDoBuild' -eq 'True') {
                if (Run-Step 'vite' { npm run build -w web }) {
                    [void](Run-Step 'bundle' { node tools/check-bundle.mjs })
                }
            }
        }
    }
}
`$res | ConvertTo-Json -Depth 4 | Set-Content -Path '$webJobResultFile' -Encoding UTF8
"@
    $encoded = [Convert]::ToBase64String([System.Text.Encoding]::Unicode.GetBytes($webScript))
    $webJob = Start-Process -FilePath (Get-Command powershell).Source -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-EncodedCommand', $encoded) -PassThru -WindowStyle Hidden -RedirectStandardOutput $webJobLog
}

if ($rustReady) {
    Push-Location $root
    try {
        Invoke-Stage 'cargo test --workspace'   {
            try {
                if ($hasNextest) {
                    & cargo nextest run --workspace --exclude mori-desktop --no-fail-fast @cargoTargetArgs
                } else {
                    cargo test --workspace --exclude mori-desktop -j 8 @cargoTargetArgs
                }
            } finally {
                $testExit = $LASTEXITCODE
                Get-ChildItem -Path $env:TEMP -Force -ErrorAction SilentlyContinue |
                    Where-Object { $_.Name -match '^kedai-(?:test|secure-test|chg-test|chg-ws|chg-patch|idle-test|idle-scratch|tool-test|plugin-parse|tree|audit-static-data|audit-task|contract-api|contract-history|ctxzip-history|kaleido-api|p1-move|pre-seed-security|undo-conflict)(?:-|$)' } |
                    ForEach-Object { Remove-Item -LiteralPath $_.FullName -Recurse -Force -ErrorAction SilentlyContinue }
                $global:LASTEXITCODE = $testExit
            }
        }
    } finally { Pop-Location }
    Invoke-Stage 'cargo test (launcher)' {
        cargo test --manifest-path "$root\launcher\Cargo.toml" -j 8
    }
}

# ===== 第 5 段:前端测试与构建(并发泳道已完成则直接回放结果,否则同步执行)=====
if ($runWebLane) {
    $webData = $null
    if ($webJob) {
        if (-not $webJob.HasExited) {
            Write-Host "`n[并发] 等待前端验证泳道收尾 ..." -ForegroundColor Cyan
            $webJob.WaitForExit()
        }
        if (Test-Path $webJobResultFile) {
            $webData = Get-Content -Path $webJobResultFile -Raw -Encoding UTF8 | ConvertFrom-Json
            Remove-Item -Force $webJobResultFile -ErrorAction SilentlyContinue
        }
        if (Test-Path $webJobLog) { Remove-Item -Force $webJobLog -ErrorAction SilentlyContinue }
    }
    Push-Location $root
    try {
        Invoke-Stage 'web: eslint'              {
            if ($webData -and $webData.eslint) {
                if ($webData.eslint.out) { Write-Host $webData.eslint.out.Trim() }
                $global:LASTEXITCODE = [int]$webData.eslint.code
            } else { npm run lint -w web }
        }
        Invoke-Stage 'web: vue-tsc --noEmit'    {
            if ($webData -and $webData.typecheck) {
                if ($webData.typecheck.out) { Write-Host $webData.typecheck.out.Trim() }
                $global:LASTEXITCODE = [int]$webData.typecheck.code
            } else { npm run typecheck -w web }
        }
        Invoke-Stage 'web: vitest run'          {
            if ($webData -and $webData.vitest) {
                $lines = ($webData.vitest.out.Trim() -split "`n")
                if ($webData.vitest.code -ne 0) { Write-Host $webData.vitest.out.Trim() }
                else { Write-Host (($lines | Select-Object -Last 6) -join "`n") }
                $global:LASTEXITCODE = [int]$webData.vitest.code
            } else { npm test -w web }
        }
        if ($webDoBuild) {
            Invoke-Stage 'web: vite build'      {
                if ($webData -and $webData.vite) {
                    $lines = ($webData.vite.out.Trim() -split "`n")
                    if ($webData.vite.code -ne 0) { Write-Host $webData.vite.out.Trim() }
                    else { Write-Host (($lines | Select-Object -Last 6) -join "`n") }
                    $global:LASTEXITCODE = [int]$webData.vite.code
                } else { npm run build -w web }
            }
            Invoke-Stage 'web: bundle budget'   {
                if ($webData -and $webData.bundle) {
                    Write-Host $webData.bundle.out.Trim()
                    $global:LASTEXITCODE = [int]$webData.bundle.code
                } else { node tools/check-bundle.mjs }
            }
        }
    } finally { Pop-Location }
}

# ===== 性能门禁(可选,默认关闭;见 docs/功能-变更史.md 与 tools/perf-baseline.json)=====
# 需要**已在运行**的 Kedai 服务(脚本自动从 /api/bootstrap 取 token),故默认不跑,
# 避免把「没起服务」误报成门禁失败。用 -Perf 显式开启:
#   powershell -File tools/check-all.ps1 -Perf
# 服务不可用时脚本自身 exit(1),门禁显式 FAIL(fail-closed,不做自动探活降级——
# 与审计段「离线才降 WARN」的例外语义区分开:性能门禁是本地可复现的,不该静默跳过)。
if ($Perf) {
    Invoke-Stage 'perf: p95 gate' {
        node tools/perf-baseline.mjs --strict --base $PerfBase --max-p95-factor $PerfFactor
    }
} else {
    # 2026-09-17 P-12:跳过必须**显式可见**。此前该门禁默认关闭且无任何提示,
    # 收尾只打印「全部通过」,容易被误读为「性能门禁也过了」。
    # 语义不变(-Perf 仍默认关闭,因为它依赖外部服务在跑),只是把跳过这件事说出来。
    Write-Host "`n===== 性能门禁:未运行 =====" -ForegroundColor DarkYellow
    Write-Host "  该门禁需要 Kedai 服务已在 $PerfBase 运行,故默认关闭(不做自动探活降级)。" -ForegroundColor DarkYellow
    Write-Host "  需测量时:启动服务后跑  powershell -File tools/check-all.ps1 -Perf" -ForegroundColor DarkYellow
    Write-Host "  基线值见 tools/perf-baseline.json;本次未测 ≠ 性能已通过。" -ForegroundColor DarkYellow
}

Write-Host "`n===== 全部通过 =====" -ForegroundColor Green
$results | Format-Table -AutoSize
exit 0
