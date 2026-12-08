---
title: 版本更新日志
section: 版本与更新
order: 11
description: MoriTavern（森屿酒馆）各正式版本核心更新记录，从 v0.4.11 回溯至早期基础版本。
---

# 版本更新日志（Changelog）

本页汇总 MoriTavern 各正式版本面向玩家与创作者的核心更新亮点；完整提交记录与校验附件请以 [GitHub Releases](https://github.com/hanliu660-gif/MoriTavern/releases) 为准。

---

## v0.4.11（2026-12-07）

- **根治 2GB+ 大备份搬家闪退**：重构 SillyDroid / SillyTavern / TauriTavern 备份包导入引擎，采用 **ZIP64 流式索引 + 8 MB 分片落盘**，超大角色卡与图库备份在 Windows 与 Android 端均可稳定导入不爆内存。
- **兼容性与稳定性持续加固**：进一步完善多端导入异常提示与导入进度反馈。

## v0.4.10

- **NovelAI V4.5 官方请求体对齐**：同步 NovelAI V4.5 协议字段，修复自定义 NAI 连通性探测、URL 规范化与超时配置问题。
- **多生图引擎地址适配**：顺手修正同系多生图服务商 URL 拼接边界情况。

## v0.4.9

- **零知识端到端加密云同步（MoriSync）**：正式推出开源自建同步服务端 `sync-server`（Docker 1 分钟部署），强制校验 `MORIENC1` 密文头，服务端零明文、零 PII。
- **WebDAV 端到端加密 & 自定义同步范围**：支持先本地加密再同步至 WebDAV，并可自由勾选需要同步的资产类型。

## v0.4.8

- **Kedai 原生数据无损迁移**：提供老版本一键迁入路径。
- **双端启动页规范 & 移动端自定义快捷菜单**：完善 Windows 与 Android 启动体验，手机端支持精简可定制的快捷菜单。

## v0.4.7 ~ v0.4.7.1

- **开放生态工坊与官方 SDK 文档站上线**：冻结 `window.MoriTavern` v1 宿主 API，开放声明式皮肤包（Theme Pack SDK）、沙箱小挂件协议（Widget Pack）与免装 Git 的仓库直装工坊。
- **请求透视镜 & 四协议原生直连**：顶栏一键打开 Prompt Inspector（含自动递归脱敏 JSON），原生支持 OpenAI Chat Completions、OpenAI Responses、Anthropic Messages 与 Google Gemini 原生协议。

## v0.4.6

- **TT 无损搬家与真 V8 EJS / jQuery 沙箱升级**：内置真实 jQuery 3.7.1 + Lodash 4.17.21 沙箱垫片，支持 `[RENDER:BEFORE/AFTER]`、预设作用域正则自动切换、世界书去重与开局路线选择器交互。
- **移动端精简两级设置导航（Plan A）**：大幅收拢移动端设置层级并将 Agent 资产统一归口至任务模式，手机端阅读与操作更清爽。
- **应用内实时更新动态流**：在「关于」页支持手动一键检查最新版本号、更新亮点与 SHA-256 校验值。

## v0.4.5 ~ v0.4.5+st.2

- **MVU 容错抢救与 HTML 近 5 楼渲染上限**：新增小模型截断 `<UpdateVariable>` 抢救、数组类型容错与单条补丁隔离，默认只渲染最近 5 楼前端状态栏彻底告别长聊卡顿。
- **Huyasi OTA 国内高速镜像接入**：同步建立国内友好直链发布源并收紧 CSP 安全白名单。

---

> 想了解即将到来的主干测试动态？前往 [下载中心](../downloads.html) 或阅读 [正式版与金丝雀渠道说明](./channels.html)。
