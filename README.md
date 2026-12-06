<div align="center">

<img src="assets/readme/logo.png" width="96" alt="MoriTavern" />

# MoriTavern（森屿酒馆）

**开箱即用的双端本地 AI 角色扮演客户端 & 智能体工作台**

免装 Termux · 免折腾插件 · 5 套高质感实体皮肤 · Windows & Android 双端原生运行

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Release](https://img.shields.io/badge/Release-v0.4.5%2Bst.2-2ea072)](https://github.com/hanliu660-gif/MoriTavern/releases/latest)
[![Platform](https://img.shields.io/badge/Platform-Windows%20%7C%20Android-lightgrey)](https://ota.huyasi.top/mori/)
[![Stack](https://img.shields.io/badge/Built%20with-Rust%20%2B%20Vue%203%20%2B%20Tauri%202-orange)](#技术栈与本地构建)

**[⚡ 专属发布页（高速直链下载）](https://ota.huyasi.top/mori/)** · **[📦 GitHub Releases](https://github.com/hanliu660-gif/MoriTavern/releases/latest)** · **[✨ 核心功能](#核心功能)** · **[🚀 30 秒上手](#30-秒快速上手)** · **[🔒 隐私与安全](#隐私与安全)**

</div>

---

## 核心功能

### 1. 开箱免装「酒馆四件套」
无需配置 Termux、Node 环境或四处找扩展包，下载打开即可使用全套角色扮演核心生态：

- **酒馆助手兼容与沙盒前端卡**：原生支持 PNG V2/V3、CHARX 与 JSON 角色卡，内置酒馆助手（TavernHelper）垫片与沙盒状态栏渲染；默认仅渲染最近 5 楼，长聊不卡顿，老楼层按需一键展开。
- **EJS 模板与 MVU 容错抢救**：内置 EJS 提示词模板、12 锚点预设与 `<UpdateVariable><JSONPatch>` 变量协议；遇到小模型截断或标签未闭合时自动抢救，单条补丁异常自动隔离。
- **百楼结构化记忆表格与压缩**：长剧情自动维护角色、关系、服饰、背包、地点与事件结构表，随消息回溯自动回滚；支持配置全局副 API 进行摘要压缩与单步撤销。
- **剧情小手机 & 多角色群聊**：内置独立沙盒剧情小手机（朋友圈、点赞、角色回复、内心日记与番外小剧场）；多角色群聊支持合写 / 自然接话 / 轮流 / 点将四种策略，附带单人角色卡提取器。

### 2. 全生态一键搬家 & 多端同步
- **一键迁入 SillyTavern / TauriTavern（TT）/ SillyDroid**：支持本机目录只读扫描与官方备份 ZIP 导入，角色卡、聊天记录、世界书、预设、正则、快速回复、人设面具 7 大类资产一步迁移（严格不读取密钥），并支持原生双向导出。
- **局域网直连 + WebDAV 多端同步**：电脑与手机同 Wi-Fi 配对码高速同步，支持安全的**双向增量合并**与可选的**单向镜像对齐**（同步删减项前自动落盘备份），绝不覆盖本机 API Key。

### 3. 沉浸阅读、5 套高辨识度皮肤与贴心护航
- **5 套双色实体主题皮肤**：**森屿木屋**（胡桃木 × 缝线森绿皮革 × 黄铜）、**实体合成器**（拉丝铝 × OLED 点阵 × 机械键帽）、**重浮雕陶瓷**（双光源白陶 / 墨玉黑陶）、**晨露晶透**（果冻高光胶囊 / 深海水母）、**深海液态玻璃**（冰川浅蓝 / 经典深海蓝夜），全部支持浅色与黑夜模式。
- **剧场长文排版 & 单卡专属预设**：默认去气泡轻小说式通栏阅读，随时切回经典气泡；每张角色卡可单独绑定专属预设与主角面具，切卡自动生效。
- **后台生成完成系统通知**：发完消息直接锁屏或切去刷别的应用，回复生成完毕自动推送 Android 原生通知或 Windows 任务栏提醒。
- **安全模式 + 零密钥抢救备份**：连续启动异常自动进入安全模式（暂停全部 HTML/JS 渲染且保留原配置），并可随时一键导出不含 API Key 的整库抢救 JSON。

### 4. 创作与效率扩展
- **全栈生图工作台 & 艺术画廊**：接入 5 大主流生图引擎，每条对话一键配图或框选精绘，手机端作品自动防污染系统相册。
- **多角色语音朗读（TTS）**：为不同角色绑定专属音色，支持点击朗读或回复完成自动连播。
- **公益站友好优化**：内置路由体检、思考强度一键切换与上下文前缀缓存护卫，顶栏实时查看上下文水位与缓存命中率。
- **内置任务工作台（Agent 模式）**：一键切换任务模式，支持多步自动规划、多附件分析、自定义可视化执行流程、工作区文件 diff 回滚与三档命令权限审计。

---

## 下载安装

| 平台 | 推荐下载 | 说明 |
| --- | --- | --- |
| **Windows 64 位（便携版）** | [高速直链（Huyasi OTA）](https://ota.huyasi.top/mori/) / [GitHub Releases](https://github.com/hanliu660-gif/MoriTavern/releases/latest) | 解压双击 `MoriTavern.exe` 即用，免装运行环境（需 Win10/11 自带 WebView2） |
| **Android（arm64-v8a）** | [高速直链（Huyasi OTA）](https://ota.huyasi.top/mori/) / [GitHub Releases](https://github.com/hanliu660-gif/MoriTavern/releases/latest) | 支持 Android 11+，打开即用，免装 Termux |

> 个人开源项目未购买商业代码签名，Windows 首次运行如遇 SmartScreen 提示，点击「更多信息 → 仍要运行」即可。后续更新可在应用内「设置 → 高级与关于 → 检查更新」一键核对版本与 SHA-256。

---

## 30 秒快速上手

首次打开内置 **「⚡ 快速玩酒馆 · 极速起飞（5 步）」** 引导，照着点 5 下直接开聊：

1. **导角色卡**：点击左栏底部「导入卡」（手机在底栏「角色库」抽屉），支持 PNG / CHARX / JSON；老玩家直接走「综合导入 / 导出」一键迁入 ST / TT / SillyDroid 备份。
2. **导预设**：在「设置 → 酒馆与创作 → 提示词注入」导入预设 JSON 并启用；单张卡换专属预设点聊天顶栏 `⋯` 绑定。
3. **填 API**：在「设置 → 连接与模型 → 连接配置」填入接口地址与 API Key，拉取模型列表并测试连通。
4. **插件与四件套**：酒馆助手、EJS、记忆表格、剧情小手机已开箱内置免装；额外扩展统一在「设置 → Agent 与任务 → 扩展资产库」管理。
5. **改正则 / 开前端卡**：在「设置 → 高级与关于 → 脚本管理」编辑全局或单卡正则；带状态栏/按钮的前端卡在聊天顶栏开启「HTML」与「JS 已授权」即可交互。

---

## 隐私与安全

- **100% 开源免费（MIT）**：无任何付费功能、会员解锁、广告或遥测统计。
- **纯本地优先**：所有角色卡、聊天记录、世界书与图片均存在你自己的设备中；API Key 使用 Windows DPAPI / Android Keystore 本地加密，不以明文导出，同步与抢救备份均严格排除密钥。
- **无静默外联**：除你自行填写的 LLM / 生图 / TTS / WebDAV 服务地址外，仅在你手动点击「检查更新」时向 `ota.huyasi.top` 发起一次只读 GET 请求获取版本号与 SHA-256。
- **高权限默认关闭**：任务模式的文件工作区读写与本地命令 / Android Shizuku 执行默认关闭，仅在用户主动开启并逐条确认后执行。

---

## 技术栈与本地构建

- **架构**：Tauri 2（桌面 / Android 原生壳） + Rust（`axum` / `tokio` / `rusqlite`） + Vue 3（Vite / Pinia / Tailwind CSS v4）
- **本地运行**：需要 Node.js ≥ 18 与 Rust 工具链。

```powershell
# 安装依赖
npm ci

# 开发模式（前端热更新 + 后端服务）
cargo run -p kedai-server
npm run dev -w web

# 生产构建（Windows 便携版）
npm run build:portable

# 全量校验与测试
npm test -w web
cargo test --manifest-path server-rs/Cargo.toml
```

---

## 开源致谢与协议

- **维护与开发**：千飞夏
- **协议**：[MIT License](LICENSE)（完全免费开源）
- **特别致谢**：
  - 本项目基于开源项目 [Sata1949/kedai](https://github.com/Sata1949/kedai)（MIT License，原作者 **十七凌云**）深度二次开发，衷心感谢上游作者的杰出开源贡献。
  - MVU 变量系统协议参考 [MagicalAstrogy/MagVarUpdate](https://github.com/MagicalAstrogy/MagVarUpdate)（MIT License），酒馆生态兼容层参考 SillyTavern 社区公开约定。
