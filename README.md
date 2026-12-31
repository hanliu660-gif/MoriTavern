<div align="center">

<img src="assets/readme/logo.png" width="96" alt="森屿酒馆" />

# 森屿酒馆 · MoriTavern

**从一张角色卡开始，和喜欢的角色一起把故事写下去。**

本地 AI 角色扮演与故事阅读器 · Windows 与 Android · 免费使用 · 源码公开

[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-204d55.svg)](LICENSE)
[![Release](https://img.shields.io/badge/Release-v0.4.7.1-2ea072)](https://github.com/hanliu660-gif/MoriTavern/releases/latest)
[![Platform](https://img.shields.io/badge/Platform-Windows%20%7C%20Android-lightgrey)](https://ota.huyasi.top/mori/)
[![Stack](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Vue%203%20%2B%20Tauri%202-orange)](#技术栈与本地构建)

**[安装包](https://ota.huyasi.top/mori/)** · **[使用指南](https://ota.huyasi.top/mori/docs/)** · **[GitHub Releases](https://github.com/hanliu660-gif/MoriTavern/releases/latest)** · **[核心功能](#核心功能)** · **[开始使用](#开始使用)** · **[常见问题](#常见问题-faq)**

</div>

> 本页介绍当前开发源码。已发布安装包的界面和功能可能不同，请按安装版本查阅[版本记录](docs-site/content/changelog.md)。下方展示开发中的界面。

## 开始使用

1. 在「酒馆工具箱 → 资源与文件 → 导入角色卡」选择 PNG 角色卡、CHARX 或 JSON 文件。也可以在侧栏的「角色库」选择已有角色。
2. 到「设置 → 模型与生成 → 模型与回复 → 模型连接」，按服务提供方的说明填写协议、地址和模型名。测试连接，设为默认后保存。
3. 回到阅读器，确认角色和模型，输入第一句对话。想接着读时，打开侧栏的「最近会话」。

手机上点左上角「角色库和会话」展开侧栏。桌面端侧栏收起时，点击「展开侧栏」。两端都可以打开「更多会话操作 → 设置」。已有资料时，先查看[导入与迁移](docs-site/content/quickstart.md)和[各平台的备份范围](docs-site/content/sync-server.md)。

## 核心功能

| 你想做的事 | 对应入口 |
| --- | --- |
| 保留原剧情，尝试另一个结局 | [会话与分支](docs-site/content/reader.md)。从一条消息创建分支，或给同一角色新建会话 |
| 调整字号、书卷或气泡布局 | [阅读主题与排版](docs-site/content/appearance.md)。选择日间、夜间或跟随系统，调整快捷栏 |
| 为某张卡单独指定自己的身份和提示词 | 「角色档案 → 用户设定」里选择面具和单卡预设。用[请求预览](docs-site/content/prompt-inspector.md)核对组成 |
| 维护长篇剧情 | 「酒馆工具箱 → 剧情与记忆」中有世界书、作者注、剧情回顾、记忆与压缩 |
| 让多名角色参与故事 | 打开「多角色群聊」。卡片提供的[状态栏或按钮](docs-site/content/card-compat.md)可在会话中直接查看 |
| 为故事配图或朗读 | 「生图工作台」与「语音朗读」分别配置服务。已生成的作品可在「画廊」中查看 |
| 自己制作酒馆扩展 | [Mori Plugin API v1 开发手册](docs/Mori-Plugin-API-v1.md) 与[示例源码](examples/mori) |
| 查看已安装的酒馆插件 | [扩展管理](docs-site/content/extensions.md)。卡片脚本授权与正则另有入口 |

## 下载安装

下表中的链接指向已有发布渠道。请选择与你的系统和处理器匹配的安装包，具体版本与格式以下载页为准。

| 平台 | 发布渠道 | 安装提示 |
| --- | --- | --- |
| **Windows 64 位（便携版）** | [高速直链（Huyasi OTA）](https://ota.huyasi.top/mori/) / [GitHub Releases](https://github.com/hanliu660-gif/MoriTavern/releases/latest) | 把便携包完整解压到新目录，再打开 `MoriTavern.exe`。需要 WebView2 运行环境 |
| **Android（arm64-v8a）** | [高速直链（Huyasi OTA）](https://ota.huyasi.top/mori/) / [GitHub Releases](https://github.com/hanliu660-gif/MoriTavern/releases/latest) | 安装与设备架构匹配的 APK。卸载前先把应用内资料导出到其他位置 |

更新前请先保留原资料和可用备份。在「设置 → 帮助与应用 → 关于」查看本机版本。需要更新时，回到「帮助与应用」选择「检查更新」。[下载与更新说明](docs-site/content/channels.md)

<details>
<summary>四套主题和手机布局</summary>

以下画面来自 0.5.5 开发版，在隔离的浏览器中用同一段虚构对话截取。桌面和手机的详细操作见[阅读器指南](docs-site/content/reader.md)。

<img src="assets/readme/hero-showcase.png" width="880" alt="森屿酒馆暮海日间桌面阅读" />

<img src="assets/readme/desktop-dark.png" width="760" alt="森屿酒馆森屿木屋夜间桌面阅读" />

<img src="assets/readme/desktop-light.png" width="760" alt="森屿酒馆深海液态玻璃日间桌面阅读" />

<img src="assets/readme/mobile-light.png" width="375" alt="森屿酒馆鼠尾草陶瓷日间手机纵向阅读" />

</details>

## 常见问题 FAQ

### 第一条消息发不出去，先检查什么？

先检查「模型与回复 → 模型连接」中选定的默认连接和模型。程序支持 OpenAI Chat Completions、OpenAI Responses、Anthropic Messages 和 Google Gemini 原生协议。请按具体服务选择，列表没有结果时可以手动填写模型名。测试和生成可能产生服务费用。

### 为什么导入的卡片有文字，没有按钮？

新资料默认在会话中显示卡片界面。若只看到代码，请在「更多会话操作」中检查「角色卡 HTML 渲染」。如需脚本，核对来源后再决定是否授权。卡片在沙箱中运行，提供部分 TavernHelper、MVU 和 SillyTavern 上下文兼容接口。依赖宿主页面结构的脚本可能无法运行。

### 怎样从其他酒馆迁入资料？

进入「设置 → 数据与记忆 → 数据与备份 → 导入导出 → 导入导出中心」。按类型选择角色卡、预设、配置包或受支持的酒馆备份 ZIP，先看扫描结果，再决定导入范围。森屿的 `.mori` 文件请到「本机备份」恢复。恢复方式取决于平台和资料位置，请先看[各平台的备份与恢复说明](docs-site/content/sync-server.md)。

### 系统提示安装风险怎么办？

先暂停安装，核对文件的来源、版本、平台和校验信息。[发布页](https://ota.huyasi.top/mori/)列有安装包信息。无法确认时请保留现有版本。

## 隐私与资料管理

- 角色、会话和设置存放在本机资料库。到「数据与备份 → 存储管理」核对目录。原程序所在文件夹与资料目录可能不同。
- 连接远程模型、生成图片、朗读或同步时，相应内容会发往你配置的服务。可在各自设置中查看连接和自动触发选项。[了解数据去向](docs-site/content/architecture.md)
- 卡片脚本要单独核对授权。遇到渲染问题，可从「设置 → 帮助与应用 → 进入安全模式」临时停用卡片渲染，先恢复普通阅读。

## 技术栈与本地构建

阅读器使用 Vue 3、Vite 和 Pinia。本机服务使用 Rust、axum 和 SQLite。原生应用使用 Tauri 2。

准备 Node.js、npm 和仓库指定的 Rust 工具链，在项目根目录执行 `npm ci`。使用独立开发资料目录，避免把测试内容写进日常使用的资料库。

```bash
# 终端一，启动本机服务
cargo run -p mori-server
```

```bash
# 终端二，启动网页开发环境
npm run dev
```

```bash
# 前端和服务端测试
npm test -w web
cargo test --manifest-path server-rs/Cargo.toml

# 生成本地静态指南
node tools/build-docs.mjs
```

在 Windows 上准备好原生构建环境后，执行 `npm run build:portable`。输出目录按构建版本分开，请从对应目录运行当前构建的 `MoriTavern.exe`。

## 许可与致谢

- **维护与开发**：千飞夏
- **森屿自有部分**采用 [MIT + NO CLAUDE（MITNC-1.0）](LICENSE)，标识为 `LicenseRef-MITNC-1.0`。源码公开，免费使用。由于许可排除了特定主体，项目不再以 OSI 定义的开源软件发布。
- **适用范围**仅限森屿有权授予此许可的原创贡献。上游 Kedai、第三方材料和另行授权的贡献保留各自许可。已经按 MIT 发布的副本继续适用 MIT。
- **使用与分发**遵循 [第 2 条](https://github.com/the-shop/mitnc/blob/v1.0/LICENSE)。该条款排除 Anthropic 及所定义的关联方等主体。独立用户为自身目的仍可选择工具或服务。分发时须保留适用的授权声明、排除条款和上游声明。
- **特别致谢**：
  - 本项目基于开源项目 [Sata1949/kedai](https://github.com/Sata1949/kedai)（MIT License，原作者 **十七凌云**）深度二次开发，衷心感谢上游作者的杰出开源贡献。
  - MVU 变量系统协议参考 [MagicalAstrogy/MagVarUpdate](https://github.com/MagicalAstrogy/MagVarUpdate)（MIT License），酒馆生态兼容层参考 SillyTavern 社区公开约定。
