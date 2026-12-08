# AGENTS.md — Kedai 开发说明

> 本文件仅供开发 agent 阅读，用于代码维护、测试与构建；它不是产品运行时提示词，禁止注入聊天模型。
> 产品运行时主 Agent 提示词统一保存在 `DATA_DIR/AGENTS_RUNTIME.md`，由后端文件服务、Engine 与设置页共用同一路径。

## 项目范围

- Rust 后端：`server-rs/`
- Vue 前端：`web/`
- 桌面壳：`src-tauri/`
- 数据目录(运行时,不进仓库)：`DATA_DIR` 环境变量 > `%APPDATA%\com.kedai.app\data\`(已含用户数据时) > 项目根 `data\`；解析逻辑见 `server-rs/src/config.rs`。
- **产品定性(2026-09-28 拍板)**：Kedai 是**通用 LLM 智能体 harness**，界面上的角色扮演 / 任务工作台是**平级的双顶层模式**；垂直能力(编码 / 文学等)一律以**官方能力包**形态交付——常量声明 + 设置开关 + 缺省值切换(按需再叠加「启用时追加注入段」)，**默认关、显式启用**，不新建插件机制、不侵入内核架构。产品定性叙述的三处同源：`README.md` 首段、`MAINTENANCE.md` §1 定位句、`docs/功能.md` 抬头定性段——改一处必须三处同步。

## 实现约定

- 面向用户的提示、错误和代码注释使用简体中文。
- 修改核心行为先写失败测试，再做最小实现。
- 不泄露聊天正文、API Key 或本地真实数据。
- 不顺手实现未要求的安全/API 批次。**Git 提交按下方「Git 提交纪律」执行（2026-09-15 起由「一律不提交」改为「完成并验证后按体例提交」）。**

## 酒馆兼容知识库(kb/,2026-10-31 起)

**动卡层 / 世界书 / 宏 / 正则 / 变量 / 沙箱之前,先查 `kb/` —— 它是 Kedai 与酒馆(SillyTavern)生态
差异的结构化契约库(**73 条 / 9 域**（全部 9 域已覆盖，含 4 条 Discord 社区实战契约）,**已提交 `5fd6b58` 并入 git**;遗留收口项见 `../交接文档.md` §8.1 末表),
每条都带 `kedai.evidence`(本仓路径:行号)。**

```bash
node tools/kb.mjs gaps                 # 全部缺口(missing/differs/partial),按优先级排
node tools/kb.mjs gaps --domain regex  # 按域看缺口
node tools/kb.mjs query --priority P0  # 只看高危(违反会导致卡行为错乱)
node tools/kb.mjs show <id>            # 单条详情(spec/kedai 现状/sources 指针)
```

- **校验**:`node tools/check-kb.mjs`(已接 `check-all.ps1`,与文档门禁同列最前,共 27 个阶段中调用顺序为第 4 个)。
- **★ 许可红线**:上游 SillyTavern / ST-Prompt-Template 是 **AGPL-3.0**、酒馆助手是 **PolyForm 非商用**,
  而本仓是 **MIT 公开仓** ⇒ `kb/` **只存行为契约、禁止贴上游源码片段**;校验器 K6 会自动拦截代码状字符串。
  要精确到实现时用 `sources.ref` 写**上游线上指针**(如 `https://github.com/SillyTavern/SillyTavern/blob/release/public/scripts/world-info.js#L4943-L4978`)——**禁止写本机绝对路径**(本仓是公开仓)。
- **准则**:以**官方文档**为准(千夏 2026-10-30 拍板「毕竟卡都是以这两个为基本写的」);源码只补文档写不到的实现级细节。
- **新增条目**:id 格式 `<域>.<子域>.<名>`;写完**必须登记 `kb/index.json`** 的 `domains.<域>.entries`(否则 K4 报双向不一致);evidence 必须实际读过、不许猜。
- 详细规范见 `kb/README.md`;工程级背景见 `../交接文档.md` §8.1。

## 酒馆「整页前端卡」渲染链路(本机分支独占,2026-10-29 起)

酒馆生态的卡常用正则脚本把 `<start>…</start>` 换成**一整页 HTML + 内联脚本**(Vue/MVU/ST 全局 API
装配界面)。本机分支分三层处理,**动其中任一层前先看 `docs/功能-变更史/05-2026-10-07起.md` 的 `2026-10-29-carda` /
`2026-10-29-b1r` · `2026-10-29-b1s` 条目**(门面 `docs/功能-变更史.md` 里有分卷表):

1. **静态内联**(`web/src/render.ts` 的 `renderScopedScripts` + `cssSanitize.ts`):作用域化 CSS。
   `sanitizeScopedCss` 放行 `@media/@supports/@container/@layer/@scope`(`@font-face` 按上游 F-P0 安全口径禁止);
   `scopeSelector` 把 `:root`/`html`/`body` 折叠到容器本体(否则成死选择器,令牌全灭);
   `sanitizeVisibleHtml` 需保留语义容器标签与 `hidden` 布尔属性。
2. **整页 + 带脚本**(`web/src/inlineCardRegistry.ts` 的 `isScriptedPageDocument` → `buildInlineCardHtml` → `inlineCardRegistry` →
   `useResourceFrames`,并由 `render.ts` 统一 re-export):把 HTML 投进 `/resource-frame.html` 的真实文档宿主,卡脚本才能看到真实 DOM。
   帧内垫片在 `server-rs/src/api/resource_frame_template.html`(TavernHelper / Mvu / ST 全局 /
   jQuery-lite / lodash / 存储 shim / 补发 `DOMContentLoaded` / `updateVariablesWith` /
   `createChatMessages` / `triggerSlash` / 高度只量 body)。**该文件是 `include_str!` 常量,改完必须重编 Rust。**
3. **作者远程资源页**(`buildRemoteResourceHtml`):只认 https,走同一宿主文档;不要为整页卡另造 iframe。

已知边界:卡内 `import … from 'https://…/+esm'` 这类 CDN ES module 顶层依赖跑不了(沙箱不支持
import/export);CSP 里 `style-src` 未放行 `cdnjs` 故 Font Awesome 图标空白。

## 任务模式机制要点(2026-08-28 重构后)

- 后端任务引擎分两层:`server-rs/src/services/task_service/`(任务 CRUD/状态/取消/事件)与 `server-rs/src/services/task_engine/`(批次 4 六模式底座:ModeExecutor/TaskRunContext/事件桥;legacy/solo/multi/plan/team/custom 六个执行器均在此,统一派发点见 `task_engine/mod.rs`);任务状态为枚举 `TaskStatus`/`TaskStepStatus`/`TaskSubtaskStatus`,运行模式为 `TaskRunMode`(`models/types.rs`,serde snake_case 字符串,落盘与 API 线格式不变)。六模式语义见 `docs/功能.md`。
- 数据流:DB 写入成功后 `TaskService` 经 broadcast 通道发射 `SseEvent::Task`,`GET /api/tasks/events` 转发为 SSE;前端 `web/src/stores/task.ts` 事件驱动精确刷新(无轮询;断线指数退避重连 + 5s 兜底轮询)。新增事件 kind 需前后端四处同步(枚举 `TaskEventKind`/发射点/`web/src/api/types.ts` 的 TS union/store 刷新映射;末项由 `stores/task.ts` 的 `never` 穷尽断言兜底)。
- 提示词共享原语在 `server-rs/src/services/prompt_kit.rs`(世界书过滤/注入合成/占位符渲染/`untrusted_boundary`),引擎与任务双侧调用,勿在任一侧复制实现。
- 双模式提示词隔离由类型承载(`RoleplayPromptConfig`/`TaskPromptConfig`,settings.json 线格式不变);新增涉及双模式的设置字段时,继承/隔离规则先读 `docs/契约-协议与配置.md`。
- **轮次与交付(TMR 批,2026-10-19;TMR2 批,2026-10-20)**:任务主循环轮次默认不限(`Some(0)` 哨兵,`task_engine/solo.rs`);聊天 AGENT 仍用 `settings.max_tool_rounds`(默认 32);agentgo 子 agent 任务路径继承不限、聊天路径用设置值。任务侧另有连续无新信息只读守卫(`ToolBudget.readonly_streak_limit=8`,先提醒再熔断；TQUAL-15 起新读取/验证事实或实质修改清零，失败写入与同内容重写不算进展)与文件交付门槛(`task_engine/delivery.rs`:绑定工作区+写工具+Solo/Multi/Team;声明了必需文件时缺失即 Done→Partial,未声明时零文件变更降级)。**SKY-6(2026-10-23)**:team 集成主(`TeamMain.after` 非空)同时关闭连续只读与声明文件无进展两个计数闸门;语义熔断对纯读工具(`is_workspace_readonly_tool`:fs_read/fs_glob/fs_grep)用**整窗阈值**(任务侧 7 次不熔断、第 8 次才熔断),审计/终审的只读工具面直接把语义熔断置 `min_calls=0` 关闭位(`semantic_guard=None` 是回退聊天侧值,不是关闭)。team 审计/终审经 `task_engine/team_audit.rs` 只读工作区工具核对文件,失败回退纯文本。TMR2 起 team 规划器为子目标声明 `TaskStep.files`,运行期经 `models/ownership.rs` 的 `WriteOwnership`(声明归属 + 首写者认领)拦截 `fs_write/fs_edit/fs_patch` 跨主写;任务详情顶层 `delivery` 返回必需/变更/缺失摘要,成果卡「交付校验」展示;`bash` 写文件仍不受所有权约束(TMR-L1)。判据与边界见 `docs/计划.md`「TMR-1~TMR-7」与 `docs/遗留.md` §二十九。

## 验证命令

```powershell
# 后端测试(2026-10-31 起推荐 nextest,实测快 7.6 倍;未装则回退 cargo test)
cargo nextest run --workspace --no-fail-fast
# 回退 / 无 nextest 的机器:
cargo test --manifest-path server-rs/Cargo.toml -j 8
npm test -w web
npm run build -w web
cargo build --manifest-path server-rs/Cargo.toml
```

- **后端测试优先 `cargo nextest`（2026-10-31 接入；首次实测 1781 例 108.7s vs 原生 827s，快 7.6 倍——该例数是当时静态 1794 的口径，**现行静态 1797 / nextest 运行时 1784 例**，以 `node tools/count-tests.mjs` 现取为准）**：
  `cargo nextest run --workspace --no-fail-fast`。原理：`cargo test` 只在单个测试二进制内部并行，
  63 个集成测试文件之间是**串行**的；nextest 是**跨二进制的进程级并行**。
  ⚠️ **必须带 `--no-fail-fast`**：nextest 默认 fail-fast（一失败即取消剩余），实测默认只跑 **1417 例**（当时运行时 1781，掐掉约 1/5），
  **会让门禁覆盖率静默下降**。
  ⚠️ **输出格式不同**（`PASS [ 0.123s] 二进制::测试名`，不是 libtest 的 `test result: ok`）；
  失败退出码 **100**（原生是 101），两者都非 0，门禁只判非 0，兼容。
  `tools/check-all.ps1` 已做「装了就用 / 没装自动回退 cargo test」检测（阶段名保持 `cargo test --workspace`）。
  安装：`cargo install cargo-nextest --locked`；CI 用 `taiki-e/install-action@nextest` 装预编译版。
  详见 `../编译与测试提速-权威文档.md` §2.1（三步叠加效果）/ §2.2（为什么 nextest 快 7.6 倍）。

- **`cargo test` 统一带 `-j 8`**:本机历史上默认并行度下 rustc 自身可能崩溃(`STATUS_STACK_BUFFER_OVERRUN`),报错却伪装成「依赖 rlib 缺失」,照它改依赖只会越改越偏;遇到该形态先降并发复跑,不要改依赖(详见 `docs/经验.md` 条目 29)。**2026-09-17 P-13 实测**:冷 target 全并行(16 jobs)与 `-j 4/6/8` 五轮均 1157 passed / 0 failed,历史故障**未复现**,故上限由 2 放宽到 8(取 8 而非不限制,是为与 `build.ps1` 等重活并发时留内存余量);矩阵与依据见 `docs/经验.md` 条目 29。

## 长输出处理(2026-11-07 起)

Codex 的 `tool_output_token_limit` 默认 10000 token,且**截断只保留开头、丢掉尾部**(日志里会出现 `Warning: truncated output (original token count: N)`)。测试与构建日志的失败证据常在尾部或中段,整篇灌进上下文的结果是「既付了 token,又丢了证据,还要重读」。

- **命令输出落文件,只回摘要**:PowerShell 中原生程序结束后立即保存 `$LASTEXITCODE`，再把独立的 `exit=N` 行追加到**同一日志**。`$?` 是布尔值，不能当原生退出码。示例（替换首条验证命令即可；日志放仓外）：
  ```powershell
  $log = Join-Path $env:TEMP 'kedai-check.log'
  node tools/check-arch.mjs > $log 2>&1
  $code = $LASTEXITCODE
  "`nexit=$code" >> $log
  npm run log:digest -- $log
  # 若写成包装脚本，最后执行 exit $code，保留原命令退出码；交互会话只查看 $code。
  ```
  Bash 对应 `command > "$log" 2>&1; code=$?; printf '\nexit=%s\n' "$code" >> "$log"; npm run log:digest -- "$log"`，包装脚本最后 `exit "$code"`。没有显式退出码时，摘要只给失败线索，**不把未命中等同于成功**；摘要工具自身退出 0 仅表示摘要成功。
- **摘要预算**:文本与 `--json` 均默认且最多 16000 UTF-8 字节（含元数据、JSON 转义和结尾换行，不是 token 数）；可用 `--max-bytes 4096` 进一步收紧。默认上下文各 20 行、最多 20 个合并窗口；长行或预算截断会注明未展示失败数量与首个行号，原文不受影响。
- **不要只截末尾**:本仓库的失败常在日志末段,但更常见的坑是「只看末尾就以为找到了根因」——`logdigest` 会报出首个失败位于全文百分之几处,低于 90% 时说明错误在中间,必须按窗口回读。
- **小日志不必整段回传**:低于 8000 字符会提示可直接读取，但摘要仍展示退出码/失败线索并受同一预算约束；头尾回退同样计入保留量。
- **证据不足时按行号回读**,不要整篇重读:`--- 第 N 行起 ---` 标记给出窗口起点。
- 该规则**不改变**既有验证命令,只约束「命令输出如何回传给模型」。

## 真实模型实测(2026-10-06 起:测试与验收的唯一基准)

- **口径**:所有批次的收口验收一律以**真实模型实测**为准——mock / 桩(`CONNECTOR=mock`、`stub-llm.mjs` 类工具)只是回归网,不构成验收证据;「测试全绿」仅在真实模型实测同样通过时才算数。单测 / 集成测试照常带 mock 隔离跑,职责是回归保护。
- **provider(固定)**:commandcode 网关 `https://api.commandcode.ai/provider/v1`(设置页可整段粘贴含 `/chat/completions` 的完整 URL,后端自动剥后缀),模型 `deepseek/deepseek-v4.1-flash`。该模型带推理(`reasoning_tokens`):探针 `max_tokens` 给太小会出现「HTTP 200 但 `content` 为空」——连通性判据看状态码与 `usage`,取可见回复把 `max_tokens` 抬到 ≥256。
- **凭据**:只存本机**仓外**(`D:\kedai-bench-run\realmodel.env` 与各隔离实例 DATA_DIR 的 `settings.json`)。本仓为公开仓:**禁止**把 key 写进仓库任何文件、提交正文或文档值。注意配置回退链——**目标 DATA_DIR 已有 `settings.json` 时,`.env` 的 `OPENAI_*` 不生效**(机制见 `docs/经验.md` E76)。
- **流程(隔离实例,前置纪律见 `docs/经验.md` E75)**:环境变量前缀启动
  `MSYS_NO_PATHCONV=1 DATA_DIR=<基准目录>/data-<批次> PORT=30xx LOG_DIR=... server-rs/target/debug/kedai-server.exe`（`<基准目录>` 自制；历史值为 `D:/kedai-bench-run`，**本机已无 D 盘**）,
  启动后**先核对日志 `"data_dir":"..."` 行**再做任何写操作;连接经 `PUT /api/settings` 配置(base_url / key / model)。探针:角色扮演 `node tools/bench/e2e-probe.mjs`、任务 `node tools/bench/task-probe.mjs`、最小连通 `POST /api/chat/generate-raw`(或直连上游 `D:\kedai-bench-run\probe-provider.mjs`)。
- **证据**:命令与关键输出(JSON / 日志)落 `<基准目录>\<批次>-evidence\`（历史为 `D:\kedai-bench-run\`，本机无 D 盘）;提交正文写「真实模型实测通过 + 证据路径 + 关键结论」。
- **豁免**:纯文档 / 样式批次至少跑一次最小连通冒烟并在提交正文说明;确实不可测时(如离线)显式说明理由。

## 构建提醒(后续模型必读)

- **发版与构建默认仅打 Windows（PC）+ Android（2026-12-08 千夏拍板）**：日常迭代与发版（含本地 `.\build.ps1 -All` 及 GitHub Actions `release-dual.yml` 推送 `v*.*.*` / `canary` 标签）**暂时只构建 Windows 便携版与 Android ARM64 APK**，避免单次全平台构建耗时过长；Linux / macOS / iOS Beta / 鸿蒙 NEXT 保留为按需手动触发（Actions `workflow_dispatch` 选 `linux-macos` / `all` / `harmony-only` 等，或本地显式执行 `tools/build-harmony-so.ps1`），未明确要求时不要自动构建其他平台。
- **改完任何前后端代码后,`dist\` 下的 exe 与项目根 `Kedai.exe` 不会自动更新。** 用 `target\debug\` 二进制验证通过后,交付/试用 exe 版前必须跑一次 `.\build.ps1`(默认双端同步:前端 + release + 便携版 + 构建指纹 sidecar;详见 MAINTENANCE.md §4)。只改了代码只跑过 debug,不等于 exe 版已更新。
- 快速迭代优先用 `.\build.ps1 -TestOnly`（**2026-11-03 起档位由 Cargo profile 承载，不再用 RUSTFLAGS 切档**：默认 `release` 档 `lto=false`，单端热重编实测 **89s**，前端未动带 `-NoWeb` 仅 **4s**；`-Dist` 走 thin LTO 发布档，改一行 **170s**，仅在发版/归档时需要）或 `.\build.ps1 -Dev`（debug profile + 不打包便携版）。日常全量双端同步打包用 `.\build.ps1`。注意 `-Dev` 与 `-TestOnly` **不能同时用**(脚本主动抛错:语义重叠)，`-Dev` 与 `-WithPortable` 也互斥。发布归档用 `.\tools\pack-7z.ps1 -Build`（已自动带 `-Dist`）。**`-Fast` 仍可传但是无操作别名**——切档方式的变更原因见 `编译与测试提速-权威文档.md` §3.3。
- **本机环境**:裸 PowerShell/cmd/Git Bash 里可能没有 cargo 环境(MSVC toolchain 未注入)。构建/测试前先执行
  `call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat"`,
  或在已加载 vcvars64 的 shell 里再调用 build.ps1 / cargo;Git Bash 中可用 `cmd //c "<bat 包装>"` 形式嵌套。
- Windows 上 curl 直接 `-d` 中文 JSON 会被编码破坏(invalid unicode code point);中文请求体一律写 UTF-8 文件后用 `--data-binary "@file"`。

## Git 提交纪律(2026-09-15 修订:此前为「不提交 Git」)

- **完成一批改动并验证通过后,按仓库体例提交。** 不再要求「一律不提交」——旧纪律导致改动长期滞留工作区,
  无法用 `git log` 追溯「哪次改动为哪批需求服务」,也让回滚失去粒度。
- **提交信息体例**:Conventional Commits 前缀 + 中文 scope 与描述,沿用既有 commit 风格。
  例:`refactor(架构治理): 三结合彻底落地——…`、`fix(可观测性): …`。
  正文写清三件事:**改了什么 / 为何这么改 / 验证证据(实际跑过的命令与结果)**。
- **粒度**:一个逻辑批次一个提交;互不相关的改动不混进同一提交。工作区同时存在多条线时,
  按主题分多次提交(必要时用 `git add <path>` 逐个指定),不要一把 `git add -A` 了事。
- **不提交**:构建产物与其 sidecar(`dist/`、`target/`、`Kedai.exe`、`*.lnk` 等,`.gitignore` 已覆盖)、
  用户数据(`data/`)、密钥(`.env`)、开发 agent 的会话目录(`.zcode/`)。
- **提交前的最低验证**:改了后端跑 `cargo nextest run --workspace --no-fail-fast`（无 nextest 则 `cargo test --manifest-path server-rs/Cargo.toml -j 8`）;
  改了前端跑 `npm test -w web`;只改文档可跳过测试,但仍要跑 `node tools/check-arch.mjs` 与
  `node tools/count-tests.mjs --check` 确认门禁不漂移。**涉及模型链路的改动另须附真实模型实测
  证据(见上「真实模型实测」节);纯文档 / 样式批次按其豁免条款执行。**
- **分支**:主干 `main` + 平台分支 `kedai-Win` / `kedai-Android`(模型见 `docs/契约-协议与配置.md`)。
  远端 `origin` 为 **GitHub 公开仓**(2026-09-29 由私有转公开);推送前先确认当前分支,不要在平台分支上提交共享代码。
  公开仓意味着**提交历史、分支、PR/Issue 全部对外可见**——勿把密钥、本机路径、用户数据写进任何提交。
- **分支创建**:不得随意新建分支;长期分支只有 `main` + 两个平台分支,临时分支仅限 PR 流程,
  合并后即刻删除(本地与远端)——规则见 `docs/契约-协议与配置.md` 的「平台分支契约」§三。
- **非琐碎改动走 PR(2026-09-27 起;2026-09-29~10-11 暂停;2026-10-11 起为服务端强制)**:动生产代码、门禁脚本(`tools/check-*`)、`.github/workflows/`、
  契约文档的批次,走「功能分支 → PR → **CI 状态检查绿** → merge」(单人项目不要求 review,看检查即可);
  2026-10-11 分支保护开启后,**任何改动(含纯文档)都须过 PR**——直推 `main` 被 GitHub 一律拒绝(含 admin);
  原「纯文档与注释批次可直接推 `main`」例外作废。保护配置见下条与 `docs/遗留.md` CI-PROT-1 追注。
  **分支保护已开启(2026-10-11,原「诚实边界」表述退役)**:main 实配 require PR(0 approval)+
  required status checks(`check` / `check-ubuntu`)+ `enforce_admins` + 禁 force-push / 禁删除——
  **直推 `main` 被服务端拒绝(含 admin),流程纪律首次成为机器强制**;本机 `pre-push` 与本机门禁照旧,
  走 PR 后 CI 在分支上给出独立校验。配置 GET 实测与沿革见 `docs/遗留.md` CI-PROT-1 追注。
- **云端 CI 恢复(2026-10-11)**:`ci` / `ci-linux` 两档已 `gh workflow enable` 回 active——2026-09-29 起的
  服务端停用系账号计费阻断,经实测已解除(dispatch run `38101599784` 正常启动执行;同轮暴露并修复一处
  Linux 专属 clippy 缺陷,提交 `e631ea4`)。提交纪律恢复「完成验证后推送 `origin`」:积压 20 笔已于
  2026-10-11 经 **PR #7** 推送闭合(合并 `99bd700`;含停用期全部内容的云端复核补齐);今后一律走
  「临时分支 → PR → CI 绿 → merge」,推送前跑全量 `tools/check-all.ps1`。
  **本机推送注意**:`pre-push` 钩子在本环境会因 `经验.md` E69 的 SIGPIPE 被杀(门禁已过、推送未完成)
  ——等价做法是**预跑** `tools/check-all.ps1 -Quick` 后 `git push --no-verify`,推送后一律以
  `git ls-remote` 验收,别读日志结论。始末与恢复清单执行情况见 `docs/遗留.md` CI-BILL-1 追注。
- **不改写历史**:不 `rebase`/`amend` 已推送的提交;`docs/archive/` 下的历史文档只读不改。
- **⚠️ 上述「主干 `main` / 平台分支 / main 分支保护 / 走 PR」段落的适用范围(2026-11-02 追注)**:
  这些描述的是**上游 `main` 的云端流程**。本机现役分支是 `feat/st-compat`,**独立演进、不推 `main`、
  不向上游提任何东西**(2026-11-02 定案,取代旧的「合流决策」),推送目标是 `github` 私有备份远端,
  因此 main 分支保护与 `check`/`check-ubuntu` 两档 required checks **对本机不生效**。本机实际生效的
  提交纪律是:**改完 → 跑 `tools/check-all.ps1`(推送前 `-Quick`)→ 提交 → 推送**,分支创建与合并规则
  同样只约束上游贡献流程。原段落保留作历史与「将来若恢复上游流程」的参照。
