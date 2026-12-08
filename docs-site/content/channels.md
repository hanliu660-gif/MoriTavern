---
title: 正式版与金丝雀渠道
section: 指南
order: 4
description: 了解 MoriTavern 正式版（Stable）与金丝雀测试版（Canary / Pre-release）的区别、数据备份纪律与 SHA-256 核验方式。
---

# 正式版（Stable）与金丝雀（Canary）渠道说明

为了让日常养老玩家用得安心，同时给喜欢尝鲜与提前适配角色卡/插件的创作者提供快速通道，森屿酒馆在 [下载中心](../downloads.html) 区分了 **正式版（Stable）** 与 **金丝雀（Canary）** 两个发布渠道。

## 一、两个渠道有什么区别？

| 维度 | 正式版（Stable） | 金丝雀（Canary / Pre-release） |
| --- | --- | --- |
| **定位** | 面向全部日常玩家与长剧情用户，稳定优先 | 面向愿意提前体验主干新特性与架构改进的尝鲜玩家及创作者 |
| **发版节奏** | 通过全量门禁、自动化测试与实机验收后按语义化版本号发布（如 `v0.4.11`） | 按主干重要里程碑滚动发布 Pre-release，更新频率更高 |
| **应用内「检查更新」** | 默认**只检查正式版**清单，绝不会把普通玩家静默推向测试版 | 需主动在官网 [下载中心](../downloads.html?channel=canary) 或 GitHub Releases 手动获取 |
| **数据兼容与回退** | 支持从旧正式版无缝覆盖升级，SQLite 升级前自动触发 `DB-2` 本地备份 | 不保证跨大版本直接降回旧正式版；升级尝鲜前建议先手动导出备份 |

## 二、切换金丝雀前的安全习惯

1. **先导出一键零密钥备份**：在应用内打开「设置 → 数据与记忆 → 抢救备份 / 综合导出」，保存一份完整备份（严格不含 API Key）。
2. **建议独立便携目录试用（Windows）**：Windows 端本身是免安装便携版，你可以把金丝雀压缩包解压到单独的新文件夹里试跑，完全不影响主力正式版目录。
3. **遇到问题请附带版本号反馈**：在 [GitHub Issues](https://github.com/hanliu660-gif/MoriTavern/issues) 反馈时，附带「关于」页里的构建版本与脱敏后的「请求透视镜」快照，能帮助本喵和作者最快定位。

## 三、国内直链与 SHA-256 核验

森屿酒馆同时提供 **Huyasi OTA（国内友好高速节点）** 与 **GitHub Releases** 两个官方下载源，两处安装包字节级完全一致。

在 Windows PowerShell 中可通过以下命令核对下载文件的 SHA-256 是否与官网展示一致：

```powershell
Get-FileHash .\MoriTavern-v0.4.11-win64-portable.zip -Algorithm SHA256
```

在 macOS / Linux / Android Termux 中可使用：

```bash
sha256sum MoriTavern-v0.4.11-android-arm64.apk
```

> **安全边界重申**：森屿酒馆没有任何静默热更新或后台外联。只有在「设置 → 高级与关于」中手动点击「检查更新」时，才会向 `ota.huyasi.top` 发起一次只读 GET 请求读取最新版本号与校验值。
