---
title: 开放 API 与挂件/插件开发
section: 创作者与 API
order: 10
description: 使用 window.MoriTavern v1 宿主 API、沙箱 Widget 挂件协议、JSON 工具插件与 Markdown Skill 扩展森屿酒馆。
---

# 前端小挂件、开放 API 与插件开发指南

除了声明式皮肤包，森屿酒馆还为开发者提供 4 种清晰的扩展方式，全部保持 **Windows & Android 双端零依赖兼容**。

## 一、统一开放宿主 API：`window.MoriTavern`（v1）

森屿启动时会在全局挂出冻结版本契约 `window.MoriTavern`（同时保留 `window.KedaiUI` 别名），并向 `window` 派发 `mori:ready` 事件：

```js
window.addEventListener('mori:ready', () => {
  const api = window.MoriTavern;
  console.log('API 版本:', api.apiVersion, api.capabilities);
  // => { themes: true, widgets: true, promptInspector: true, nativeDialects: ['chat-completions','responses','anthropic','gemini'], tavernHelperSandbox: true }
});
```

公开命名空间一览：

- `MoriTavern.version` / `MoriTavern.apiVersion` / `MoriTavern.capabilities`：版本与特性位探测
- `MoriTavern.themes`：`register(def)` / `unregister(id)` / `apply(id)` / `list()` / `getActive()`
- `MoriTavern.events`：`on(event, handler)` / `emit(event, payload)`
- `MoriTavern.ui`：`toast(message, kind)`
- `MoriTavern.extensions`：`syncThemes()`

## 二、开发沙箱前端小挂件（Widget Pack）

小挂件适合制作 **TRPG 骰子、好感度仪表盘、快捷咒语面板、任务备忘录** 等工具，在隔离沙箱内运行（`sandbox="allow-scripts"`），通过受控 `postMessage` 与森屿交互：

### 目录结构

```text
my-dice-widget/
├── manifest.json
└── index.html
```

### `manifest.json`

```json
{
  "id": "my-trpg-dice",
  "name": "跑团骰子小挂件",
  "version": "1.0.0",
  "kind": "widget",
  "author": "你的署名",
  "description": "快捷投骰并一键填入聊天输入框",
  "permissions": ["ui:toast", "chat:insert-input"],
  "entry": "index.html"
}
```

### `index.html` 与宿主通信协议（`channel: 'mori-widget'`）

```html
<button onclick="sendRoll()">投掷 1d20 并填入输入框</button>
<script>
  function sendRoll() {
    const val = Math.floor(Math.random() * 20) + 1;
    // 将文本填入当前聊天输入框
    parent.postMessage({
      channel: 'mori-widget',
      type: 'insert-input',
      text: `[检定 1d20] 结果：${val}`
    }, '*');
    // 触发宿主轻提示
    parent.postMessage({
      channel: 'mori-widget',
      type: 'toast',
      kind: 'success',
      text: `投出了 ${val} 点！`
    }, '*');
  }
</script>
```

> 你可以直接在森屿「扩展与皮肤工坊」里点击安装内置的 **「跑团骰子小挂件（官方示例）」** 立即实机体验！

## 三、JSON 工具插件、Skills 与 MCP

- **Skills（提示词技能包）**：纯 Markdown 文件，在「扩展资产库 → 技能」中直接新增、分组、启停，支持按需挂载给 Agent。
- **JSON 工具插件**：通过声明式 JSON 定义可调用工具，供 Agent / 任务模式自动调用。
- **MCP 服务器**：在「设置 → Agent 与任务」中配置标准 Model Context Protocol 服务器，支持单台启停与热重启。

## 四、安全护栏说明

- **来源域名审批**：从非默认可信域名（默认白名单含 `github.com`、`gitee.com`、`gitlab.com`、`ota.huyasi.top`）安装扩展时，森屿会弹窗要求用户显式确认信任该域名；同时严禁 `http://` 明文及内网/回环地址（SSRF 防护）。
- **一键安全模式**：如第三方扩展或皮肤导致界面异常，可在「扩展与皮肤工坊」右上角一键开启 **安全模式**，瞬间卸载全部第三方皮肤并暂停全部挂件，零丢档恢复。
