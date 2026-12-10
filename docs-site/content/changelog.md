---
title: 版本更新日志
section: 版本与更新
order: 11
description: MoriTavern（森屿酒馆）各正式版本核心更新记录，从 v0.5.1 回溯至早期基础版本。
---

# 版本更新日志（Changelog）

本页汇总 MoriTavern 各正式版本面向玩家与创作者的核心更新亮点；完整提交记录与校验附件请以 [GitHub Releases](https://github.com/hanliu660-gif/MoriTavern/releases) 为准。

---

## v0.5.1（2026-12-10）

- **2M 上下文与 128K 输出全栈统一 + 巨型酒馆预设完整兼容**：
  - **2M / 128K 生成参数全栈对齐**：将聊天发送校验（`api/chat.rs`）、设置更新校验、预设采样同步与前端滑块统一升级至 `max_tokens: 1..=131,072`、`max_context_tokens: 65,536..=2,097,152`（64K–2M），根治同步 Gemini 2M 预设（如狐神抚）采样参数后报「生成参数超出安全上限」的问题。
  - **巨型酒馆预设脚本与快照优化**：支持 5MB+ 内嵌图片与控制台 UI 的已授权预设/卡级脚本（放宽卡级长驻沙箱 boot 上限至 12 MB、预设快照自动去重瘦身并增加 1MB 兜底逐级裁剪），根治「角色卡脚本启动消息过大」与重试叠加重复红字提示。
  - **预设正则与思维链彻底兜底**：后端补齐 `extensions.SPreset.RegexBinding` 提取与 `raw_extra` 编辑保护，合并三层正则时启用项优先于全局停用副本；冷启动自动拉取当前激活预设与内嵌脚本；前端在角色卡正则之前隔离未消费的 `<think_nya~?>` / `<report_nya~?>`，并在 `<StatusPlaceHolderImpl/>` 与行首正文块前止损，杜绝思维链被角色卡正则腰斩或吞掉状态栏。
- **快捷工具箱四入口交互重构与移动端精修**：
  - **世界书**：重构为「当前对话已激活 / 未启用与其他」两层总览与一键开关，点词条进二级编辑可一键返回。
  - **提示词与预设**：原生预设置顶、从工具箱进入首屏直达预设切换卡，移动端预设库下拉框独占整行防挤成单字，未激活时给出清晰切换指引。
  - **脚本与正则**：升级三页签默认进「正则」（聚合全局/预设/角色卡三层开关且已激活置顶）与实时「MVU 变量」树；移动端筛选栏与条目卡片收紧为单行筛选 + 双行卡片。
  - **皮肤与挂件工坊**：正名并与正则解耦。

## v0.5.0（2026-12-09）

- **酒馆生态 100% 兼容对齐大版本（SillyTavern + JS-Slash-Runner v4.13.0 + MVU + ST-Prompt-Template）**：
  - **统一 JSR v4.13.0 隔离运行时与跨帧中枢**：将 `sandbox` / `resource-frame` / `render-frame` 三端收口为同一套同步运行时与唯一宿主中枢，完整支持同步 `getChatMessages` / `getVariables` / `getWorldbookNames`、82 项 `tavern_events` + 9 项 `iframe_events`、跨帧变长 `eventEmit`、`initializeGlobal`/`waitGlobalInitialized`、可解析 ESM 卡级脚本与世界书绑定脚本（`uid: 1000001`）、预设/全局脚本、流式 `generate`/`generateRaw`、Tavern Regex JS API、`registerMacroLike`、`injectPrompts`/`uninjectPrompts` 及后端 `POST /api/sessions/:id/slash` STscript 管道执行；同时严守不透明沙箱安全边界（不放行 `allow-same-origin`、拦截危险扩展安装与 SSRF）。
  - **MVU 变量与真实 YAML 引擎重整**：前后端升级真 YAML 解析 `[InitVar]`（完整支持列表、内联元组、`<<:` 合并键、`$meta` 剥离与 `initialized_lorebooks`），根治 VWD 解包误截断真实数组，补齐 `<Update>` 别名、RFC 6901/6902 全操作（`add`/`insert`/`copy`/`test`/含点键名）、完整 `Mvu` 全局 API、真 Zod `registerMvuSchema` 校验转换、删消息/切 swipe 回滚与编辑消息自动重算。
  - **高保真前端渲染与排版引擎**：单遍顺序正则（完整覆盖用户/思考/无损破坏性正则、尊重原始 flags、`runOnEdit` 与 `<script>` 内 `$1` 上下文安全替换）、直出 HTML 样式与 `.custom-*` 双选择器、`=200x100` 图片尺寸、`__下划线__` 与 `<q>` 对话引号、多 `<pre>` 正文混排与 `100vh` 视口高度收敛；同步消除暗色主题下状态栏 iframe 透明圆角露白边、多余白滚动条与内联 module 3 秒阻塞。
  - **世界书、宏与 EJS 引擎补齐**：世界书升级按消息数计时（`scanDepth`/`sticky`/`cooldown`/`delay`）、`extensions.position` 0..=7、6 项 `match_*`、`characterFilter`/`triggers` 与关键词宏展开；宏补齐 Moment.js `{{datetimeformat}}`、块级 `{{trim}}`/`{{//}}`、`{{random}}`/`{{pick}}` 等全量语法；EJS 引擎支持数组原地修改、真实回调索引、带深度/角色的 `injectPrompt`、真实 `jsonPatch` 与 `fancy-regex` 先行断言。
- **正文文字大小调节**：在「设置 → 界面」新增聊天正文文字大小调节（12–24px 档位与实时预览）。

## v0.4.14（2026-12-09）

- **根治复杂角色卡状态栏触发整窗卡死（沙箱双层加固）**：
  - **独立离屏虚拟宿主文档**：在 `resource-frame`、`render-panel` 与 `sandbox` 三个隔离运行环境中，将 `window.parent.document` 切换为独立离屏 `HTMLDocument`（内置 `#chat` 容器），彻底切断 `parent.document.documentElement` 与 iframe 自身 DOM 的混同；既修复了监听宿主皮肤属性并回调改自身 `<html>` 的状态栏（如多风格主题终端卡）无限自激微任务死循环的问题，又完整保留宽屏 `<style>` 注入与虚拟输入框 `#send_textarea` / `#send_but` 桥接兼容。
  - **`MutationObserver` 微任务风暴熔断器**：纵深兜底截断单个事件循环周期内连续自激超限的观察者回调并让出主线程绘制，连续多轮异常自激自动断开监听，防止任意异常角色卡脚本锁死应用界面。
- **官网与文档站极速软路由体验升级**：精简官网核心文案结构，上线零重载软路由与按需样式切换，顶栏菜单与文档页签切换无刷新秒开。

## v0.4.13（2026-12-09）

- **全新「角色档案与存档统计中心」（Character Hub）**：点击聊天顶栏角色名、角色书架或右键菜单「角色档案」即可一键唤出单卡独立工作台，涵盖 **存档与统计 / 世界书与绑定 / 用户设定 / 概览** 四个视图：
  - **双轨游玩时长 & 净字数统计**：零数据库变更独立持久化，支持历史对话自动估算 + 活跃会话心跳累计（不重复计费），自动剥离 `<think>` / `<UpdateVariable>` / 图片标签后统计角色与用户净字数、占比条与会话体积。
  - **全部聊天记录与分支管理**：同屏展示角色所有会话的 2 行净文本摘要、消息数、字数、体积与相对时间，支持一键切换、删除与新开对话。
  - **单卡快捷操作闭环**：内置标签增删（同步写入 V2/V3 卡片）、星标收藏（联动书架筛选）、PNG/JSON 导出、复制角色卡副本、世界书/人设快捷跳转，且全组件按需懒加载、零首屏体积负担。
- **鸿蒙 NEXT 设备识别与折叠屏/手机端布局优化**：修复官网在鸿蒙 NEXT（OpenHarmony / ArkWeb）浏览器中的设备识别优先级，并微调小屏空状态 2×2 快捷网格与折叠屏展开态输入栏紧凑排版。
- **双端极速发版与跨平台兜底机制**：日常正式发版默认优先构建 **Windows 便携版 + Android 签名 APK**（大幅缩短发版等待），官网下载中心自动跨版本回填 macOS / Linux / 鸿蒙最新可用包，确保各平台链接始终有效。

## v0.4.12（2026-12-08）

- **双端安装包极致瘦身**：全面优化正式发布构建参数（`opt-level = "s"` + 全量 LTO + `codegen-units = 1` + `panic = "abort"`）并启用 Android 资源裁剪与 `.so` 压缩（完整保留 Android 15/16+ 16KB 页对齐），**Windows 便携压缩包由 19.26 MB 降至约 12.5 MB**（主程序 54.3 → 27.2 MB），**Android 签名 APK 由 47.85 MB 降至约 15.6 MB（直降 67%）**。
- **全六平台跨端底座与发版体系**：补齐 Apple Keychain（macOS / iOS）与 Unix `0600` 主密钥（Linux / 鸿蒙）的 AES-256-GCM 静态加密存储，统一非 Windows 平台 `rustls-tls`，扩展 Linux（`.AppImage` / `.deb` / `.rpm`）、macOS（Apple Silicon & Intel `.dmg`）、iOS 侧载 `.ipa`（Beta）与鸿蒙 NEXT 独立壳 `.hap`（Beta）构建流水线。
- **全仓架构深度重构与稳定性收口**：将全仓 34 个超千行核心生产文件全部拆分收敛至千行以内（文件体量基线清零），补全前后端依赖/安全审计与 5,000+ 自动化回归验证，修复沙箱宏转义、行内代码误截断等边界缺陷。
- **全新官网与文档站上线**：统一全站导航与 5 套皮肤联动，新增独立双渠道下载中心（支持正式版 / 金丝雀切换与 6 平台矩阵），文档扩充至 11 篇并支持每页一键「复制 Markdown」。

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
