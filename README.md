<div align="center">

<img src="assets/readme/logo.png" width="96" alt="MoriTavern" />

# MoriTavern（森屿酒馆）

**开箱免装「酒馆四件套」的本地双端角色扮演客户端与智能体工作台。**

免装 Termux · 免折腾插件 · 本地优先 · Windows & Android 双端原生运行

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Android-lightgrey)](#下载与构建)
[![Backend](https://img.shields.io/badge/backend-Rust-orange)](server-rs/)
[![Frontend](https://img.shields.io/badge/frontend-Vue%203-42b883)](web/)

[上游溯源](#上游溯源与致谢) · [开箱免装四件套](#开箱免装酒馆四件套) · [功能亮点](#功能亮点) · [安全与隐私声明](#安全与隐私声明) · [快速开始](#快速开始)

</div>

> **上游溯源声明（MIT License）**：本项目 **MoriTavern（森屿酒馆）** 由 **千飞夏** 基于开源项目 [Sata1949/kedai](https://github.com/Sata1949/kedai)（MIT 协议，原作者十七凌云）深度二次开发与持续演进，采用独立应用名称、独立包名（`io.moritavern.client`）与独立数据目录，可与原版 Kedai 并存互不覆盖。

---

## 这是什么

**MoriTavern（森屿酒馆）** 是一款**本地运行的双模式客户端**（角色扮演酒馆 + 通用 LLM 智能体工作台），以 Rust + Vue 3 + Tauri 2 构建，面向不想折腾 Termux / Node 环境、希望下载即用的电脑与手机玩家。

| 模式 | 面向 | 你能做什么 |
|---|---|---|
| 🎭 **角色扮演（森屿酒馆）** | 沉浸式 RP 与长篇创作 | 开箱即享 SillyTavern 7 类一键搬家、酒馆助手垫片、EJS 模板、MVU 容错抢救、单卡专属预设、多角色群聊、结构化记忆表格、剧情小手机、后台生成完成通知与安全模式抢救备份 |
| 🗂️ **任务工作台（Agent）** | 让模型真正干活 | 下发目标自动拆解计划、派子智能体执行、汇总成果并做交付校验；支持多附件、工作区 diff 回滚与三档命令权限审计 |

## 开箱免装「酒馆四件套」

告别「先装 Termux → 再装 Node → 再一个个配扩展」的门槛，MoriTavern 原生内置常用核心生态能力：

1. **酒馆助手（TavernHelper）垫片与沙盒渲染**：支持 ST V2/V3 角色卡内嵌前端状态栏、通用 iframe 一键折叠、HTML 渲染深度限制（默认只渲染最近 5 楼、老楼层按需点击展开）与严格 CSP/域名白名单隔离。
2. **EJS 提示词模板与 MVU 容错抢救**：内置 EJS 模板求值、12 锚点预设与 `<UpdateVariable><JSONPatch>` 变量协议；支持未闭合标签抢救、GLM 数组字符串自愈与单条 patch 失败隔离，告别小模型截断毁档。
3. **结构化记忆表格与可视化压缩**：长对话（100+ 楼）自动维护角色 / 关系 / 服饰 / 背包 / 地点 / 事件结构表，随消息回溯自动回滚；支持全局默认副 API 摘要与单步撤销。
4. **剧情联动小手机与多角色群聊**：独立沙盒剧情小手机（朋友圈 / 点赞 / 角色秒回 / 内心日记 / 番外小剧场）；多角色群聊支持独立舞台提示词、按需合并世界书、屏蔽单人 RPG 独白与单卡提取器。

## 相比上游 v0.4.2 的重点演进

- **独立隔离共存**：独立包名 `io.moritavern.client`、Windows 便携版 `MoriTavern.exe`、独立 `%APPDATA%\io.moritavern.client\` 目录与 Android 独立端口（3002），与原版共存互不干扰。
- **后台生成完成系统通知**：发完消息可直接息屏或切后台，回复生成完毕自动推送 Android 原生通知 / Windows 任务栏提示 / 浏览器通知，点开即看。
- **安全模式 + 一键整库抢救备份**：连续 3 次启动异常自动进入安全模式（强制关闭全部 HTML/JS 渲染，绝不覆写原偏好），并可随时一键导出不含 API Key 的整库抢救备份 JSON，彻底消除魔改卡白屏卡死风险。
- **单卡专属预设绑定**：聊天顶栏可为每张角色卡绑定独立 ST 预设，切卡自动生效、不污染全局默认预设。
- **SillyTavern 7 类资产一键搬家 + 双向导出**：只读探测本机酒馆目录或官方备份 ZIP（上限 256MB），绝不读取 `secrets.json`。
- **局域网直连 + WebDAV 多端同步**：电脑与手机同 Wi-Fi 配对码增量双向同步，同步前自动备份，绝不覆盖本机密钥。
- **全栈生图工作台、多角色 TTS 与公益站路由体检**：内置 5 大生图引擎、艺术画廊、按角色音色朗读与 V1–V4 公益站路由体检。

## 安全与隐私声明

- **零遥测与纯本地存储**：无任何统计上报、埋点或自动热更新；聊天记录、角色卡、世界书与 API Key 仅存本机（Windows DPAPI / Android Keystore 加密）。除用户自行填写的 LLM / 生图 / TTS / WebDAV 地址外，仅当用户在「关于」页**手动点击「检查更新」**时，才向自建静态下载站 `https://ota.huyasi.top/meta/apps/` 发起一次纯只读 GET 请求（不携带任何用户标识或本地数据），用于核对最新版本号与 SHA256。
- **免费开源**：遵循 MIT 协议完全免费分发，无任何收费功能、付费解锁或导流群。
- **高权限能力明示（默认关闭 / 显式授权）**：
  - **数据目录与工作区读写**（读 / 写）：读写用户选定的数据目录（保存角色卡、数据库、导入导出件与生图作品）；仅在任务模式用户主动绑定工作区后读写对应目录。
  - **可选本地命令 / Android Shizuku 执行**（读 / 写 / 删）：默认关闭，仅在用户于任务模式显式开启并逐条授权后执行命令。
  - **应用内不可逆删除**（删）：删除角色卡、会话、世界书或清空数据前均需二次确认，建议配合「整库抢救备份」使用。

## 下载与构建

### Windows 便携版

- 产物目录：`dist/MoriTavern-portable/MoriTavern.exe`
- 解压即用，无需安装 Node.js 或 Rust，系统需内置 Microsoft Edge WebView2 Runtime（Windows 10/11 默认自带）。
- 产物未做商业 Authenticode 代码签名，首次运行如遇 SmartScreen 提示，点击「更多信息」→「仍要运行」即可。

### Android APK

- 产物路径：`dist/android/app-universal-release.apk`（`applicationId = io.moritavern.client`，`minSdk 30` / Android 11+）。
- 支持与原版 `com.kedai.app` 同机安装共存。

## 快速开始

### 开发模式（前后端分离）

要求：Node.js ≥ 18（npm）、Rust 工具链（`cargo` / `rustup`）。

```powershell
# 1. 安装前端依赖（按 lockfile 确定性安装）
npm ci

# 2. 编译后端（debug）
cd server-rs
cargo build

# 3. 两个终端分别启动
#    终端 A：后端，监听 127.0.0.1:3001
cargo run -p kedai-server
#    终端 B：前端 HMR，监听 http://localhost:5173
npm run dev -w web
```

> 前端 HMR 路径下，改界面即时热更新；Rust 服务默认使用编译期内嵌的 `web/dist`，设置 `KEDAI_WEB_DIST` 指向磁盘目录时才用磁盘版覆盖。

### 一条命令持续增量编译

```powershell
npm run watch        # 监听前后端源码，保留 cargo target
.\start.ps1          # 自动选择最新 debug 产物并启动
```

### 全量构建（版本更新 / 交付前）

```powershell
.\build.ps1          # 前端 + Rust release + Windows 便携版 + 构建指纹
```

> 日常开发用 `npm run watch`（增量）；**版本号更新后、发布/交付前**用 `.\build.ps1`（全量双端同步，含门禁与指纹）。`.\build.ps1 -TestOnly` 只产测试版，不刷新便携版。详见 [MAINTENANCE.md](MAINTENANCE.md) §4。

### 配置

首次启动后，在「综合设置 → 连接与模型 → API 连接」填写 BASE URL / API KEY / MODEL；也可复制 `.env.example` 为 `.env` 配置 `OPENAI_BASE_URL` / `OPENAI_API_KEY`。

未配置 Key 也能体验：将 `CONNECTOR` 设为 `mock`（或让默认配置回退）即可使用演示模式。

### 三分钟试跑

1. 打开应用，点左栏「导入角色卡」，选择 `.png` 或 `.json` 卡片。
2. 选中角色，输入消息发送（Fast 模式）。
3. 切到 **Deep** 模式，输入「帮我算 12*34」→ 观察 Agent 面板中的工具调用与推理链。
4. 切到 **任务**，在「下达目标」写一个小目标，创建并执行，查看计划步骤、执行轨迹与成果。

## 技术栈

| 层 | 选型 |
|---|---|
| 桌面壳 | **Tauri 2**（窗口加载本地服务，可选 NSIS 安装包） |
| 前端 | Vue 3 + Vite + Tailwind CSS v4 + Pinia |
| 后端 | **Rust + axum + tokio** |
| 数据库 | SQLite（rusqlite，bundled） |
| 流式 | SSE（Server-Sent Events） |
| Token 计数 | tiktoken-rs（按模型自动选分词器） |
| 测试 | cargo test（单元 + API 集成）+ Vitest（前端） |

```
MoriTavern/
├── server-rs/       # Rust 后端：api / agents / services / tools / parsing / models
├── web/             # Vue 3 前端：stores / components / composables / mvu
├── src-tauri/       # Tauri 2 桌面壳与 Android 工程
├── launcher/        # 图形启动器
├── docs/            # 功能、契约、计划、经验、遗留与变更史
├── examples/        # 技能 / 工具插件 / 预设示例
├── build.ps1        # 全量构建（前端 + release + 便携版）
└── MAINTENANCE.md   # 架构、构建、API、数据库与踩坑记录
```

## 文档

| 文档 | 内容 |
|---|---|
| [docs/功能.md](docs/功能.md) | 已实现能力总览（角色扮演 / 任务 / 工具 / 上下文 / 记忆） |
| [docs/契约.md](docs/契约.md) | API、协议、配置与发布契约（字段与错误码的权威来源） |
| [docs/计划.md](docs/计划.md) | 未启动 / 待做的可执行计划 |
| [docs/遗留.md](docs/遗留.md) | 已知缺陷、设计边界与知情接受项 |
| [docs/经验.md](docs/经验.md) | 踩坑与工程经验 |
| [docs/功能-变更史.md](docs/功能-变更史.md) | 逐轮已实现条目与验证证据 |
| [MAINTENANCE.md](MAINTENANCE.md) | 面向维护者的架构、构建、启动与数据库说明 |
| [examples/README.md](examples/README.md) | 技能、工具插件与预设模板 |

## 测试与门禁

```powershell
# 后端：单元测试 + API 集成测试
cargo test --manifest-path server-rs/Cargo.toml -j 8

# 前端：单测 + 类型检查
npm test -w web
npm run typecheck -w web

# 仓库根：一键全量检查（阶段清单见 MAINTENANCE.md §2）
npm run check
```

> **验收基准**：所有批次以**真实模型实测**为唯一验收口径，mock / 单测只作回归网。凭据只存本机仓外，不写入仓库（本仓为公开仓）——口径见 [AGENTS.md](AGENTS.md) 的「真实模型实测」节。

## Roadmap

- [x] 世界书按关键词 / 正则注入
- [x] Tauri 桌面化（窗口 + 便携版 + 品牌图标）
- [x] 智能上下文压缩（可逆投影 + LLM 摘要 + 缓存感知）
- [x] 跨会话记忆蒸馏与向量化召回
- [x] 技能渐进披露与子代理调度守卫
- [x] 任务工作台六模式 + 事件 SSE + 双模式提示词隔离
- [x] 三档授权与高风险命令确认
- [x] 任务附件、执行过程三档显示、交付校验
- [ ] Oobabooga / KoboldAI 连接器适配
- [ ] 工具执行沙箱隔离
- [ ] 知识库向量检索工具

## 参与贡献

- **问题 / 建议**：优先在 [MoriTavern Issues](https://github.com/hanliu660-gif/MoriTavern/issues) 反馈，附复现步骤、版本号与日志。
- **代码 / 文档**：从 `main` 开功能分支 → 提交 PR → CI（`check` / `check-ubuntu`）通过后合并；合并后删除临时分支。
- **开发约定**：先读 [AGENTS.md](AGENTS.md) 与 [MAINTENANCE.md](MAINTENANCE.md)；改核心行为先写失败测试，再做最小实现。
- **安全**：不要在 Issue / PR 中粘贴聊天正文、API Key 或本地真实数据。

## 上游溯源与致谢

- **上游项目**：MoriTavern（森屿酒馆）基于 [Sata1949/kedai](https://github.com/Sata1949/kedai)（v0.4.2，MIT License）深度二次开发，衷心感谢原作者**十七凌云（Sata1949）**的开源贡献。
- **mvu 变量系统**（`web/src/mvu/` 与后端 `parsing/assistant/`）是 **MagVarUpdate** 的协议兼容实现：协议约定与全局脚本 API 源自 [MagicalAstrogy/MagVarUpdate](https://github.com/MagicalAstrogy/MagVarUpdate)（MIT License）。本项目为独立实现，不包含原版代码、不依赖其运行时。
- 酒馆助手（SillyTavern-Assistant）兼容层的 `<UpdateVariable><JSONPatch>` 输出协议参考 SillyTavern 社区插件生态的公开约定。
- SillyTavern 是角色卡 / 世界书 / 提示词系统的事实标准之一；本项目仅在解析与交互层做兼容，不包含其代码。

## 许可与声明

[MIT](LICENSE) © 2026 Sata1949 / © 2026 千飞夏

- 本应用**免费分发**，**不存在任何针对软件本体的收费项目**。**若你是花钱买的，那说明你上当受骗了。**
- 除用户自行配置的远程 LLM / 生图 / TTS / WebDAV 服务外，**数据不上传任何第三方**；聊天记录、角色卡、API Key 全部只存在你自己的机器上。
