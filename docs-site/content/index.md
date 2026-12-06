---
title: 森屿酒馆官方文档
section: 指南
order: 1
description: MoriTavern（森屿酒馆）玩家指南、创作者适配规范与开放生态 SDK 文档。
---

# 森屿酒馆（MoriTavern）官方文档

欢迎来到 **MoriTavern（森屿酒馆）** 的官方文档与创作者指南。

森屿酒馆是一款基于 **Rust + Vue 3 + Tauri 2** 构建的开源免费（MIT）本地 AI 角色扮演客户端与智能体工作台，支持 **Windows（18.5 MB 便携版）** 与 **Android（原生 APK，免装 Termux）** 双端运行。

## 为什么做开放生态？

- **新手 30 秒起飞**：开箱内置酒馆四件套（酒馆助手垫片、EJS & MVU 容错抢救、百楼结构化记忆表格、剧情小手机）与 5 套双色实体皮肤。
- **老玩家完全透明**：顶栏一键打开 **「请求透视镜（Prompt Inspector）」**，实时查看拼接消息树、世界书命中、Token 分布与自动脱敏 JSON；原生支持 **OpenAI / Responses / Claude / Gemini** 四大协议。
- **创作者友好开放**：提供冻结版本的 **`window.MoriTavern` v1 宿主 API**、声明式皮肤包规范、沙箱前端小挂件运行时，以及**免装 Git** 的「扩展与皮肤工坊」（直接粘贴 GitHub / Gitee 仓库链接或拖入 `.zip` / `.json` 即可安装，Windows 与安卓 100% 通用）。

## 文档导航

| 面向人群 | 推荐阅读 |
| --- | --- |
| **第一次上手的玩家** | [30 秒极速上手与 ST/TT 搬家](./quickstart.html) |
| **调预设 / 接公益站的玩家** | [请求透视镜与四协议直连指南](./prompt-inspector.html) |
| **角色卡 / 状态栏作者** | [写卡作者兼容规范（MVU / TH / ST）](./card-compat.html) |
| **界面美化 / 皮肤作者** | [5 分钟制作森屿皮肤包（Theme SDK）](./theme-sdk.html) |
| **挂件 / 插件 / Skill 开发者** | [前端挂件、开放 API 与插件开发指南](./widget-plugin-sdk.html) |

## 官方镜像与下载

- **国内高速直链发布页（Huyasi OTA）**：[https://ota.huyasi.top/mori/](https://ota.huyasi.top/mori/)
- **GitHub 开源仓库（MIT）**：[https://github.com/hanliu660-gif/MoriTavern](https://github.com/hanliu660-gif/MoriTavern)
- **GitHub Releases**：[https://github.com/hanliu660-gif/MoriTavern/releases/latest](https://github.com/hanliu660-gif/MoriTavern/releases/latest)
