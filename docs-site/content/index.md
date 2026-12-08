---
title: 森屿酒馆官方文档
section: 指南
order: 1
description: MoriTavern（森屿酒馆）玩家指南、Agent 工作台、自建零知识同步、创作者适配规范与开放生态 SDK 文档。
---

# 森屿酒馆（MoriTavern）官方文档

欢迎来到 **MoriTavern（森屿酒馆）** 的官方文档与创作者指南。

森屿酒馆是一款基于 **Rust + Vue 3 + Tauri 2** 构建的开源免费（MIT）本地 AI 角色扮演客户端与智能体工作台，正在持续扩展全平台覆盖：**Windows（约 12.5 MB 便携版）** 与 **Android（约 15.6 MB 原生 APK，免装 Termux）** 现已正式发布，**Linux / macOS** 云端构建就绪，**iOS / 鸿蒙** Beta 持续推进。

> **小提示**：每篇文档右上角都提供 **「复制 Markdown」** 按钮，写卡、做皮肤或开发插件时可直接复制全文喂给 AI 作为上下文；按下键盘 `/` 键可随时调出全站即时搜索。

## 为什么选择森屿酒馆？

- **新手 30 秒起飞**：开箱内置酒馆四件套（酒馆助手垫片、真 V8 EJS & MVU 容错抢救、百楼结构化记忆表格、剧情小手机）与 5 套双色实体皮肤。
- **老玩家完全透明**：顶栏一键打开 **「请求透视镜（Prompt Inspector）」**，实时查看拼接消息树、世界书命中、Token 分布与自动脱敏 JSON；原生支持 **OpenAI / Responses / Claude / Gemini** 四大协议。
- **隐私与多端可控**：支持同 Wi-Fi 局域网配对、WebDAV 端到端加密，以及 1 分钟 Docker 自建零知识 **MoriSync** 服务端。
- **创作者友好开放**：提供冻结版本的 **`window.MoriTavern` v1 宿主 API**、声明式皮肤包规范、沙箱前端小挂件运行时，以及**免装 Git** 的「扩展与皮肤工坊」（直接粘贴 GitHub / Gitee 仓库链接或拖入 `.zip` / `.json` 即可安装，Windows 与安卓 100% 通用）。

## 文档导航

| 面向人群 | 推荐阅读 |
| --- | --- |
| **第一次上手的玩家** | [30 秒极速上手与 ST/TT 搬家](./quickstart.html) |
| **调预设 / 接公益站的玩家** | [请求透视镜与四协议直连指南](./prompt-inspector.html) |
| **想了解正式版与金丝雀区别** | [正式版与金丝雀渠道说明](./channels.html) |
| **用任务模式 / 画布流 / MCP 的用户** | [任务模式与 Agent 工作台](./agent-workspace.html) |
| **想把电脑和手机数据安全同步** | [多端同步与自建 MoriSync 服务端](./sync-server.html) |
| **关注工程分层与安全机制** | [系统架构与安全模型](./architecture.html) |
| **角色卡 / 状态栏作者** | [写卡作者兼容规范（MVU / TH / ST）](./card-compat.html) |
| **界面美化 / 皮肤作者** | [5 分钟制作森屿皮肤包（Theme SDK）](./theme-sdk.html) |
| **挂件 / 插件 / Skill 开发者** | [开放 API 与挂件/插件开发](./widget-plugin-sdk.html) |
| **查看各版本新增与修复** | [版本更新日志（Changelog）](./changelog.html) |

## 官方下载与开源仓库

- **独立下载中心（支持正式版 / 金丝雀切换）**：[打开下载中心](../downloads.html)
- **国内高速直链发布页（Huyasi OTA）**：[https://ota.huyasi.top/mori/](https://ota.huyasi.top/mori/)
- **GitHub 开源仓库（MIT）**：[https://github.com/hanliu660-gif/MoriTavern](https://github.com/hanliu660-gif/MoriTavern)
- **GitHub Releases**：[https://github.com/hanliu660-gif/MoriTavern/releases/latest](https://github.com/hanliu660-gif/MoriTavern/releases/latest)
