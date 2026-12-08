# MoriTavern HarmonyOS NEXT（纯血鸿蒙原生壳）

本目录包含 MoriTavern 面向 **HarmonyOS NEXT（API 12 / HarmonyOS 5.0 Stage Model）** 的独立原生外壳与 Rust NAPI 桥接层：

- `harmony/rust-bridge/`：独立 Rust crate（`mori-ohos`），从仓库根 Cargo workspace 排除隔离，将 `mori-server` 与编译期内嵌的前端产物 `mori-assets` 打包为单个 `libmori_ohos.so`，通过 `napi-ohos` 向 ArkTS 暴露 `startMoriServer(filesDir, cacheDir): number`。
- `harmony/app/`：标准 HarmonyOS NEXT Stage Model 工程，使用 `EntryAbility` 唤醒内嵌本地后端，并通过全屏 `ArkWeb` 承载完整酒馆界面（支持返回键历史栈回退与 `CoreFileKit` 系统文件选择器导入角色卡 / 备份包）。

---

## 架构概览

1. `EntryAbility.onWindowStageCreate()` 读取应用沙箱 `filesDir` 与 `cacheDir`，幂等调用 `moriOhos.startMoriServer(filesDir, cacheDir)`。
2. Rust 侧在 `<filesDir>/io.moritavern.client/{data,logs}` 与 `<cacheDir>/tmp` 建好目录、写入 `DATA_DIR` / `LOG_DIR` / `TMPDIR` / `KEDAI_DATA_LOCATION_POINTER`，选择 `127.0.0.1:3002`（冲突时自动回退系统空闲端口），注册 `mori-assets` 并在独立 Tokio 多线程运行时启动 `mori-server`。
3. Rust 侧轮询本地 TCP 端口就绪后返回端口号；ArkTS 侧将 `http://127.0.0.1:<port>` 存入 `AppStorage` 并加载 `pages/Index` 的全屏 `ArkWeb`。
4. 全程零云端依赖，本地 SQLite 数据库与数据目录完全落盘在应用私有沙箱内；可与桌面端、Android 端通过局域网或自建 MoriSync / WebDAV 进行 E2EE 加密同步。

---

## 方式一：Linux 无头 CLI（`hvigorw` + CI）一键打包未签名 HAP

适用于 Ubuntu 22.04+ / GitHub Actions 无头构建环境：

### 1. 准备依赖

- Node.js 22+ 与 Rust 工具链（与仓库根 `rust-toolchain.toml` 一致）
- 安装 Rust 鸿蒙交叉编译目标：
  ```bash
  rustup target add aarch64-unknown-linux-ohos
  ```
- 安装 `libclang-dev`（供 `rquickjs` bindgen 使用）：
  ```bash
  sudo apt-get update && sudo apt-get install -y libclang-dev
  ```
- 下载并解压官方 **HarmonyOS Command Line Tools**（含 `hvigorw`、`ohpm` 与 `sdk/default/openharmony/native` NDK），导出环境变量：
  ```bash
  export OHOS_CLI_HOME=/opt/command-line-tools
  export OHOS_NDK_HOME="$OHOS_CLI_HOME/sdk/default/openharmony/native"
  export PATH="$OHOS_CLI_HOME/bin:$OHOS_CLI_HOME/tool/node/bin:$PATH"
  ```

### 2. 编译前端静态产物并打包 HAP

在仓库根目录执行：

```bash
npm ci
npm run build -w web

# Stable 正式版（输出 dist/harmony-ci/MoriTavern-v<VERSION>-ohos-arm64-v8a.hap）
bash tools/ci/build-harmony-hap.sh

# Canary 金丝雀版（输出 dist/harmony-ci/MoriTavern-v<VERSION>-canary-ohos-arm64-v8a.hap）
MORI_CHANNEL=canary bash tools/ci/build-harmony-hap.sh
```

脚本会自动：
1. 生成 OHOS NDK LLVM clang 交叉编译包装脚本并配置 `CC/CXX/AR/LINKER` 与 `BINDGEN_EXTRA_CLANG_ARGS_aarch64_unknown_linux_ohos`；
2. 编译 `harmony/rust-bridge` 生成 `libmori_ohos.so` 并复制到 `harmony/app/entry/libs/arm64-v8a/libmori_ohos.so`；
3. 调用 `hvigorw assembleHap --mode module -p product=default --no-daemon --no-parallel` 产出未签名 HAP；
4. 校验 HAP 压缩包内已包含 `libs/arm64-v8a/libmori_ohos.so` 并计算 SHA-256 与文件体积。

---

## 方式二：Windows DevEco Studio NEXT 本地模拟器 / 真机 3 步跑起来

适用于在 Windows 电脑上使用官方免费的 **DevEco Studio** 本地模拟器（`x86_64`）或华为远程真机 / USB 真机（`arm64-v8a`）直接运行调试：

1. 安装 Windows 版 **DevEco Studio 5.0+（API 12）** 并通过内置 Device Manager 创建一个本地 HarmonyOS NEXT 模拟器（或登录华为账号使用免费远程真机）。
2. 在仓库根目录打开 PowerShell，一行命令检查环境并自动交叉编译 Rust 原生内核 `libmori_ohos.so`：
   ```powershell
   # 先核对 DevEco NDK / libclang / Rust 目标是否就绪
   .\tools\build-harmony-so.ps1 -CheckEnv

   # 给 Windows 本地模拟器（x86_64）编原生库（产物自动落入 harmony/app/entry/libs/x86_64/）
   .\tools\build-harmony-so.ps1 -Arch x86_64

   # 如需连真机或华为远程真机（arm64-v8a），或一次编双架构：
   .\tools\build-harmony-so.ps1 -Arch both
   ```
3. 用 **DevEco Studio** 打开 `harmony/app` 目录：
   - 仅跑本地模拟器：直接选中 Local Emulator 点顶部绿色 **Run** 即可启动；
   - 连真机或打包签名：在 **File → Project Structure → Signing Configs** 登录个人华为账号，勾选 **Automatically generate signature** 后点 **Run**（或 **Build → Build Hap(s)** 导出安装包）。

> **本地主机单元测试（无需 HarmonyOS NDK）：**
> `napi-ohos` 与 `napi-derive-ohos` 严格门控在 `target_env = "ohos"` 下，因此可在 Windows / Linux / macOS 本机直接运行：
> ```bash
> cargo test --manifest-path harmony/rust-bridge/Cargo.toml
> cargo clippy --manifest-path harmony/rust-bridge/Cargo.toml --all-targets -- -D warnings
> ```

---

## 用户侧自签安装未签名 `.hap`（Auto-Installer / 小白调试助手）

GitHub Releases 发布的 `.hap` 为**未签名原生包**，HarmonyOS NEXT 设备安装前需要使用个人华为账号免费调试证书进行本地自签：

1. 从 GitHub Releases 或 MoriTavern 下载中心获取 `MoriTavern-v<版本>-ohos-arm64-v8a.hap`。
2. 在手机设置中开启 **开发者选项 → USB 调试**，并用数据线连接电脑（或使用支持无线调试的工具）。
3. 打开 **Auto-Installer** 或 **小白调试助手** 等社区自签安装工具，登录个人华为账号自动申请免费个人调试证书与 Profile。
4. 拖入下载好的 `.hap` 文件，点击「签名并安装」即可完成安装。

> **提示：** 若设备仍运行支持安装 APK 的 HarmonyOS 4.x，请直接使用正式版 Android APK，无需自签 HAP。
