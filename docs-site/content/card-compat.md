---
title: 写卡作者兼容规范
section: 创作者与 API
order: 8
description: MoriTavern 沙箱内置的 MVU、TavernHelper、真 jQuery 3.7.1 + Lodash 4.17.21 与 SillyTavern.getContext() 兼容 API 清单与最佳实践。
---

# 写卡作者兼容规范（MVU / TavernHelper / ST）

森屿酒馆在隔离沙箱中内置了 **MVU（MagVarUpdate）**、**酒馆助手（TavernHelper）** 与 **SillyTavern Context** 兼容垫片，绝大部分主流状态栏卡与互动角色卡无需额外安装扩展即可运行。

## 一、已原生支持的沙箱全局接口

### 1. `window.Mvu` 变量生态

- `Mvu.getVariables()` / `Mvu.getMvuData()`：返回解包后的 `{ stat_data, display_data, delta_data }`
- `Mvu.replaceMvuData(data)`：安全写回并同步持久化到宿主消息变量树（内置根键保护，防止残缺树覆盖全量状态）
- `Mvu.parseMessage(text)`：提取并清洗 `<UpdateVariable>` 标签块
- `Mvu.events`：全部 6 个标准事件常量（`VARIABLE_INITIALIZED`、`VARIABLE_UPDATE_STARTED`、`COMMAND_PARSED`、`VARIABLE_UPDATE_ENDED`、`BEFORE_MESSAGE_UPDATE`、`SINGLE_VARIABLE_UPDATED`）
- `Mvu.on` / `Mvu.off` / `Mvu.emit` / `Mvu.waitGlobalInitialized`

### 2. `window.TavernHelper` 与常用裸全局

| 分类 | 已支持方法 |
| --- | --- |
| **变量读写** | `getVariables`、`getVariable`、`replaceVariables`、`insertOrAssignVariables`、`insertVariables`、`deleteVariable`、`updateVariablesWith`、`getAllVariables` |
| **消息与生成** | `getChatMessages`（支持索引/负深度/`0-{{lastMessageId}}`/`all`）、`setChatMessages`、`createChatMessages`、`deleteChatMessages`、`getLastMessageId`、`getCurrentMessageId`、`generateRaw`、`getTokenCountAsync` |
| **世界书** | `getCharLorebooks`、`getCharWorldbookNames`、`getCurrentCharPrimaryLorebook`、`getLorebookEntries`、`getWorldbook`、`setLorebookEntries`、`createLorebookEntries`、`updateWorldbookWith` |
| **事件与按钮** | `eventOn`、`eventOnce`、`eventOff`、`eventEmit`、`eventEmitAndWait`、`eventClearEvent`、`eventClearAll`、`appendInexistentScriptButtons`、`replaceScriptButtons`、`getScriptButtons`、`getButtonEvent` |
| **宏与音频** | `substitudeMacros` / `substituteMacros`（支持 `{{user}}`、`{{char}}`、`{{lastMessageId}}`、`{{getvar::...}}`、`{{getglobalvar::...}}`）、`playAudio`、`pauseAudio`、`getAudioList`、`replaceAudioList`、`appendAudioList`、`getAudioSettings`、`setAudioSettings`、`getCurrentAudio` |
| **基础库与渲染** | 真实内置 **jQuery 3.7.1**（`$` / `jQuery`）与 **Lodash 4.17.21**（`_`）、`z`（zod 子集）、`toastr`、`errorCatched`、`getScriptId`、`navigator.clipboard.writeText`、`[RENDER:BEFORE/AFTER]`、开局路线选择器与世界书开关交互 |

### 3. `window.SillyTavern.getContext()`

提供 `chat`、`characters`、`characterId`、`name1`、`name2`、`chatMetadata`、`extensionSettings`、`event_types`、`eventSource`、`saveSettingsDebounced`、`saveMetadata`、`substituteParams`、`executeSlashCommands`、`callPopup`、`registerMacro`、`getTokenCountAsync`。

## 二、安全边界与写卡建议（避免踩坑）

1. **沙箱内禁止直接外网请求**：为了保护用户隐私与防盗密钥，角色卡沙箱内禁用了 `fetch` / `XMLHttpRequest` / `WebSocket`；请将所有样式与逻辑内联在卡内，不要依赖外部 CDN JS/CSS。
2. **不要直接跨帧读写 `window.parent.document`**：森屿使用现代 Vue 3 架构（不存在旧版 ST 的 `#chat` / `#send_textarea` DOM 结构），跨帧读写会触发沙箱拦截；请优先使用 `TavernHelper` 与 `Mvu` 标准接口。
3. **脚本语法建议**：支持多段 `<script>` 独立作用域与顶层 `await`，如使用 ESM `import`/`export` 会由兼容层自动剥离。
4. **遇到不兼容的角色卡？** 欢迎在 [GitHub Issues](https://github.com/hanliu660-gif/MoriTavern/issues) 附上报错信息或脱敏样本卡，我们会持续把真实卡片纳入自动化回归测试并补齐兼容垫片！
