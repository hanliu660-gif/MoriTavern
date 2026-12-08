---
title: 正式版与金丝雀渠道
section: 指南
order: 4
description: 了解 MoriTavern 正式版（Stable）与金丝雀测试版（Canary / Pre-release）的区别、数据备份纪律、SHA-256 核验与各平台首次安装提示。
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

## 四、各平台首次安装与校验提示

### Windows（64 位便携版 `.zip`）

- **SmartScreen 拦截放行**：个人 MIT 开源项目未购买商业代码签名证书，首次双击 `MoriTavern.exe` 如弹出蓝色 SmartScreen 窗口，点击 **「更多信息 → 仍要运行」** 即可。
- **完整性校验**：在 PowerShell 中执行 `Get-FileHash .\MoriTavern-v0.4.11-win64-portable.zip -Algorithm SHA256`，核对输出结果与 [下载中心](../downloads.html) 展示的 SHA-256 完全一致。

### macOS（Apple Silicon `arm64.dmg` / Intel `x64.dmg`）

社区版未购买 Apple 商业公证（Notarization），将 `MoriTavern.app` 拖入「应用程序」后首次打开若提示「已损坏，无法打开」或「无法验证开发者」，在「终端」执行以下一行命令清除隔离标记即可正常启动：

```bash
xattr -cr /Applications/MoriTavern.app
```

### Linux（`.AppImage` / `.deb` / `.rpm`）

下载 `.AppImage` 通用便携包后，建议先核对 `sha256sum` 并赋予可执行权限再运行（Debian / Ubuntu 与 Fedora / RHEL 用户亦可直接选用对应 `.deb` / `.rpm` 原生包）：

```bash
sha256sum MoriTavern-*-linux-x64.AppImage
chmod +x MoriTavern-*-linux-x64.AppImage
./MoriTavern-*-linux-x64.AppImage
```

### Android（ARM64 签名 `.apk`）

- 首次打开建议授予 **通知权限**，并在系统电池设置中关闭对森屿酒馆的后台省电强杀，以便发完长文消息后直接息屏，等待原生系统推送回复通知。

### iOS（Beta · 未签名侧载 `.ipa`）

森屿酒馆 iOS 端采用 Tauri 2 Mobile + WKWebView 原生封装，Beta 构建流水线已就绪，通过 GitHub Releases 提供免费开源未签名 `MoriTavern-*-ios-arm64.ipa`（零 App Store 依赖、无内购与订阅，首次云端打包发布后将在 [下载中心](../downloads.html) 自动展示直链）：

- **AltStore / SideStore（免费个人 Apple ID 自签）**：使用普通个人 Apple ID 即可自行签名侧载安装；其中普通免费签名有效期为 7 天，推荐使用 **SideStore** 在手机本地 Wi-Fi 下自动续签，无需每次连接电脑。
- **TrollStore（巨魔永久签名）**：符合系统版本的设备可直接通过 TrollStore 永久安装未签名 `.ipa`，免 7 天续签限制。
- **Apple「文件」App 直接导入角色卡**：安装后可通过系统 **「文件」App** 或应用内文件选择器直接导入 `.png` / `.json` 角色卡、世界书与备份包；数据格式与桌面 / Android 端完全互通，支持同 Wi-Fi 局域网配对及自建 MoriSync / WebDAV 端到端加密同步。

### 鸿蒙 HarmonyOS NEXT（Beta · 未签名原生 `.hap`）

面向纯血鸿蒙（HarmonyOS NEXT / API 12+）的原生未签名 `MoriTavern-*-ohos-arm64-v8a.hap`（嵌入 Rust 本地内核与离线 SQLite 数据库，不依赖安卓兼容层），Beta 构建流水线已就绪：

- **Auto-Installer / 小白调试助手自签安装**：在手机「设置 → 系统 → 开发者选项」开启调试后，使用个人华为账号申请免费调试证书，配合 **Auto-Installer** 或 **小白调试助手** 对未签名 `.hap` 重新签名并安装到本机。
- **多端数据互通**：全部数据离线本地存储，可与 Windows / macOS / Linux / Android 通过局域网配对或自建 MoriSync / WebDAV 进行零知识端到端加密同步。
- **HarmonyOS 4.x 兼容安卓设备**：如果你的设备仍运行支持安装 APK 的 HarmonyOS 4.x，无需等待或自签 `.hap`，直接前往 [下载中心](../downloads.html) 下载安装 **Android 正式版 `.apk`** 即可。
