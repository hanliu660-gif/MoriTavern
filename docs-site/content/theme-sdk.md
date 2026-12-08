---
title: 5 分钟制作森屿皮肤包
section: 创作者与 API
order: 9
description: 使用声明式 manifest.json 与 --sv-* 设计令牌制作森屿酒馆皮肤包，并支持玩家拖入 .zip/.json 或贴 GitHub/Gitee 链接一键安装。
---

# 5 分钟制作森屿皮肤包（Theme Pack SDK）

森屿酒馆的主题系统是**完全声明式且安全隔离**的：你只需要一份 `manifest.json`（可选配一个 `theme.css`），就能打造一套支持 Windows 与 Android 双端秒切的精致皮肤，玩家拖入 `.json`/`.zip` 或直接粘贴你的 GitHub / Gitee 仓库链接即可一键安装（免装 Git）。

## 一、最小可运行模板（单文件 `.json`）

把下面内容保存为 `my-parchment.json`，在森屿里打开 **「设置 → Agent 与任务 → 扩展资产库 → 扩展与皮肤工坊 → 导入 .zip / .json」**，立刻就能看到并一键应用！

```json
{
  "id": "my-parchment-theme",
  "name": "焦糖羊皮纸",
  "version": "1.0.0",
  "kind": "theme",
  "author": "你的署名",
  "description": "温暖焦糖与古籍墨迹风主题示例",
  "permissions": ["theme:tokens", "theme:css"],
  "theme": {
    "tokens": {
      "--sv-accent": "#a85d1a",
      "--sv-accent-strong": "#86460f",
      "--sv-surface": "#f7eedc",
      "--sv-surface-2": "#efe1c6",
      "--sv-ink": "#291c10",
      "--sv-muted": "#6c553d",
      "--sv-line": "#cbb38c"
    },
    "css": ":root[data-theme=\"my-parchment-theme\"] .sv-main { background: linear-gradient(180deg, #faf3e4 0%, #f0e2c7 100%); }"
  }
}
```

## 二、多文件 `.zip` 皮肤包结构（推荐托管到 GitHub / Gitee）

如果你的皮肤带有较长 CSS 样式，可以把仓库整理成如下结构：

```text
my-mori-theme/
├── manifest.json
└── theme.css
```

在 `manifest.json` 中通过 `"css_file": "theme.css"` 引用样式表：

```json
{
  "id": "starlight-indigo",
  "name": "星夜靛蓝",
  "version": "1.0.0",
  "kind": "theme",
  "author": "你的署名",
  "description": "沉静星夜配色与细腻毛玻璃边框",
  "theme": {
    "tokens": {
      "--sv-accent": "#60a5fa",
      "--sv-surface": "#0f172a",
      "--sv-surface-2": "#1e293b",
      "--sv-ink": "#e2e8f0",
      "--sv-muted": "#94a3b8",
      "--sv-line": "#334155"
    },
    "css_file": "theme.css"
  }
}
```

推送到 GitHub 或 Gitee 公开仓库后，玩家只需复制你的仓库地址（例如 `https://github.com/你的账号/my-mori-theme`）粘贴到工坊的「链接安装」，森屿会自动拉取分支归档并支持日后一键检查更新。

## 三、常用核心 CSS 变量（`--sv-*`）速查

| 变量名 | 作用说明 |
| --- | --- |
| `--sv-accent` / `--sv-accent-strong` | 主强调色（按钮高亮、选中态、链接） |
| `--sv-surface` / `--sv-surface-2` | 主卡片表面与次级面板表面背景 |
| `--sv-surface-well` | 输入框、代码块等内凹井底色 |
| `--sv-ink` / `--sv-muted` | 主文字色与次级说明文字色 |
| `--sv-line` | 卡片边框与分割线颜色 |

> **命名与作用域规范**：`manifest.id` 必须为 2–64 位小写字母、数字或连字符（且以字母开头）；自定义 CSS 请统一加上 `:root[data-theme="<你的id>"]` 前缀，避免影响其他主题。
