# 森屿酒馆维护说明

本文面向 0.5.5 源码。先看[现行功能](docs/功能.md)和[接口约定](docs/契约.md)。早期维护细节留在[上游维护记录](docs/archive/2026-12-tavern/MAINTENANCE.md)，其中的旧目录、架构图、构建命令和历史测试数字只供溯源。

## 开发环境

| 项目 | 版本或入口 | 核对方式 |
| --- | --- | --- |
| Rust 工具链 | 1.97.1 stable | 根目录 `rust-toolchain.toml`，同步检查工作流的工具链版本 |
| Node.js | 建议 24 | 安装根目录锁文件指定的工作区依赖 |
| 桌面端 | Tauri 2 | Linux 需 WebKitGTK 4.1 和 GTK 3，Windows 需 WebView2 运行时 |
| Android | JDK 17、Android SDK 36 与配套 NDK | 确认 Gradle、ABI、构建号和当前应用标识 |

使用独立开发目录和临时资料库。不要把日用资料、发布签名或连接凭据放进构建目录。测试中的外部模型、同步与图片服务优先使用独立的本地回环服务，严禁把用户内容写进样例、报告或快照。

## 目录与职责

| 修改内容 | 从这里开始 |
| --- | --- |
| 阅读器与设置导航 | `web/src/App.vue`、`components/reader/menu.ts`、`components/settings/settingsRoutes.ts` |
| 状态与缓存 | `web/src/store.ts` 汇总子模块。写入通过对应 store 的 action，新增 action 同步转发 |
| 用户数据 | `server-rs/src/services/` 与 `server-rs/src/models/db/`。区分读取失败、确实为空与数据不兼容 |
| 聊天与生成 | `agents/engine/`、`connectors/`、`api/chat_raw.rs`。普通聊天和按次授权的调用各有独立策略 |
| 角色卡 | 加载时检查当前角色、脚本摘要与授权代次。静态显示和授权执行分开测试 |
| 插件 | [开发手册](docs/Mori-Plugin-API-v1.md)、`web/src/extensions/` 与 `web/src/components/extensions/` |
| 系统桥接 | `src-tauri/src/`、`src-tauri/gen/android/`。系统返回与窗口关闭要覆盖保存中、取消和重入 |

后端与前端分层以 `tools/arch-layers.json` 为准。新增根入口与跨层依赖需核对 `node tools/check-arch.mjs`。修改端点时先写回归测试，核对 `docs/契约.md` 与 `node tools/check-contract.mjs` (6 组 MAPPINGS)。映射只覆盖登记的类型，流事件、原生桥接和实际状态切换都要另外验证。

## 常用检查

在仓库根目录准备依赖。已有个人工作树时请在独立副本安装依赖和构建，保留原有工作区及暂存状态。

```sh
npm ci
npm run typecheck -w web
npm run lint -w web
npm test -w web
npm run build
node --test tools/mori-bridge.test.mjs tools/mori-sdk.test.mjs
node tools/check-arch.mjs
node tools/check-tutorial.mjs
node tools/check-docs.mjs
node tools/check-doc-claims.mjs
node tools/count-tests.mjs --check
cargo test --locked --workspace --lib
cargo test --locked -p mori-server --test integration --no-run
```

集成用例会改变临时资料库。有共享服务的用例请按进程隔离，避免前一项修改配置影响后一项。已安装 nextest 时可用 `cargo nextest run --locked -p mori-server --test integration`。也可从构建出的测试程序用 `--list` 枚举名称，每项在空的临时资料目录中单独执行 `--exact`。包含最后一条记录和重启恢复的场景要在同一用例内保存状态。

静态清点由 `tools/count-tests.mjs` 生成。当前后端 1719 个测试(1426 单测 + 293 集成, 45 个集成文件)，前端 2403 个(319 文件)。参数化用例会展开，最终运行结果、排除项和跳过原因须与构建记录一同保存。

PowerShell 完整检查在 `tools/check-all.ps1`。若某平台缺少编译器、依赖缓存或测试硬件，单独记录缺口。不得通过删除断言、提高上限或改写结果来解决失败。

## 备份与升级

- 数据库使用 SQLite 和 WAL。建表脚本共 26 张表，另有全文索引。不要在运行时只复制主库文件。使用应用备份或停止写入后复制一致的完整目录，原件另存。
- 迁移后核对角色卡、头像、会话图片和附件的实际位置，检查当前资料库和原目录都能正确识别。迁移和恢复互斥，旧路径不能继续接收写入。
- 网页覆盖资源按版本和指纹校验。备份、同步和外部导入不能替换程序或隐式启用插件。执行插件保留在资料库之外，其本机状态不要和普通资料备份混为一谈。
- 遇到更高版本的数据结构时，先保留现场。需要回退程序时同时使用旧版本可读的完整资料副本。Android 降级不得借卸载现有应用来规避版本检查。

## 构建与验证

使用 `npm run check:version` 检查各端版本与应用身份。`npm run version:bump -- 0.5.6 --dry-run` 可预览下次变更。编号默认递增，分发前必须与最高历史编号对照，可加 `--android-code 5006` 指定更高编号。锁文件中第三方包和独立内部库的版本保持原样。

先从同一份源码重建 `web/dist`，再编译服务和原生壳。`crates/mori-assets/build.rs` 和 `crates/mori-embed` 负责编入网页资源。指纹按原始路径与内容计算。角色卡宿主脚本及模板由 `server-rs/build.rs` 独立打包。词表由 `crates/mori-vocab` 在构建时从锁定的依赖取得，运行时按需展开。

- Linux 使用 `cargo build --locked --profile dist -p mori-desktop --bin mori-desktop --features tauri/custom-protocol` 构建原生程序。实际启动时核对 WebKitGTK 环境、编辑焦点、重启和备份目录。
- Windows 可以在完整构建环境使用 `npm run build:portable`。独立检查安装目录、归档内容、中文路径、导出、WebView2 和窗口关闭。避免把旧版可执行文件、个人配置和资料目录打包。
- Android 按当前的应用标识构建正式变体。核对签名一致、版本码高于已分发版本、目标架构和资源对齐。新装、原位升级、冷启动、后台恢复、软键盘、安全区域和系统返回都需要验证。

本次变化涉及原生代码、权限和后端，采用完整安装包。构建、签名检查、使用测试资料做本机验证与对外发布是独立步骤。交付前核对应用版本、各产物 SHA-256、实测平台和可执行的恢复步骤。

## 文档与许可

用户指南在 `docs-site/content/`，运行 `node tools/build-docs.mjs` 重建静态页。保留历史链接到现行指南的重定向。演示截图只使用虚构资料并标注布局与来源。

森屿自有部分采用 MITNC-1.0，上游 Kedai 保留 MIT 许可，详见根目录 [LICENSE](LICENSE)。修改许可副本后核对 `tools/sync-license.mjs` 与文档构建结果。
