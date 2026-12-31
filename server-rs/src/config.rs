// 配置加载:环境变量 + .env,与 Node 版语义一致
use crate::data_location::{self, DataLocationPointer};
use rusqlite::{Connection, OpenFlags};
use std::env;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub host: String,
    pub port: u16,
    /// 数据目录(绝对路径):SQLite + characters + avatars
    pub data_dir: PathBuf,
    /// 用户数据根(盘符选择结果,例 `D:\MoriTavern-Data`);未选择/显式 `DATA_DIR` 时为 None。
    /// 派生关系见 `data_location::derived_paths`:data / outputs / imports。
    pub data_root: Option<PathBuf>,
    /// 图像产物目录:根模式 = `<root>/outputs/images`;旧模式 = `<data_dir>/images`。
    pub images_dir: PathBuf,
    /// 综合导入原始文件归档目录:根模式 = `<root>/imports`;旧模式 = `<data_dir>/imports`。
    pub imports_dir: PathBuf,
    /// 数据位置指针文件路径(`%APPDATA%\io.moritavern.client\data-location.json`),供 API 展示。
    pub data_location_pointer: Option<PathBuf>,
    /// 是否需要前端强制选择数据位置(无指针,或指针指向的根已不可用)。
    pub data_location_pending: bool,
    /// 是否由数据位置引导管理(显式 `KEDAI_DATA_ROOT` / `DATA_DIR` 时为 false,不弹窗)。
    pub data_location_managed: bool,
    /// 指针存在但根不可用时的原因;非空时前端必须提示重新选择。
    pub data_location_error: Option<String>,
    /// 日志目录(绝对路径)
    pub log_dir: PathBuf,
    /// web 前端产物目录;仅 `KEDAI_WEB_DIST` 显式配置时启用磁盘资源
    pub web_dist: Option<PathBuf>,
    /// "openai-compatible" | "mock"
    pub connector: String,
    /// 去掉尾部斜杠
    pub openai_base_url: String,
    pub openai_api_key: String,
    pub openai_model: String,
    pub default_temperature: f64,
    pub default_top_p: f64,
    pub default_max_tokens: u32,
    /// 上下文窗口上限(token):发送给 LLM 的历史超出后按时间裁剪
    pub default_max_context_tokens: u32,
    pub log_level: String,
    /// 本地 API bearer token,仅驻留内存;可由 KEDAI_API_TOKEN 显式覆盖。
    pub api_token: String,
    /// 是否强制 API 鉴权(仅测试构造器可关闭)。
    pub auth_required: bool,
    /// token 是否由环境或启动器显式注入。
    pub api_token_injected: bool,
    /// 非 loopback 监听须通过 KEDAI_ALLOW_REMOTE=1 显式放行。
    pub allow_remote: bool,
    /// 仅 loopback 监听可通过同源 bootstrap 向页面交付 token。
    pub bootstrap_enabled: bool,
    /// 写请求强化校验(默认关):开启后写请求必须携带 X-Kedai-Client 头
    /// 且带 Origin(堵跨站表单/图片 GET 之外的无 Origin 写旁路)。由 KEDAI_STRICT_CLIENT_HEADER=1 开启。
    pub strict_client_header: bool,
}

fn env_str(key: &str) -> Option<String> {
    env::var(key).ok().filter(|v| !v.is_empty())
}

/// 项目根目录定位:从 exe 所在目录向上逐级查找,找到同时含 `web` 与 `server-rs`(或 `data`)的目录。
/// 兼容开发(server-rs/target/debug)与发布(server-rs/target/release)两种布局。
/// 找不到时回退到当前工作目录。
fn project_root() -> PathBuf {
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            let mut cur = Some(dir.to_path_buf());
            for _ in 0..6 {
                if let Some(p) = cur {
                    if p.join("web").is_dir()
                        && (p.join("server-rs").is_dir() || p.join("data").is_dir())
                    {
                        return p;
                    }
                    cur = p.parent().map(|x| x.to_path_buf());
                }
            }
        }
    }
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// 用户级统一数据目录(独立共存隔离):
/// Windows 上为 %APPDATA%\io.moritavern.client\data(与 Tauri 桌面版同一目录,见 src-tauri/lib.rs),
/// 避免直接覆写上游 %APPDATA%\io.moritavern.client\data。
/// 仅当该目录已含用户数据时才返回 Some——空壳目录(曾启动过一次但没真正用过)不抢占。
/// 非 Windows 或无用户数据时返回 None,回退项目根 data/。
fn canonical_user_data_dir() -> Option<PathBuf> {
    let appdata = env::var_os("APPDATA").filter(|v| !v.is_empty())?;
    let dir = PathBuf::from(appdata)
        .join("io.moritavern.client")
        .join("data");
    if dir_has_user_data(&dir) {
        Some(dir)
    } else {
        None
    }
}

/// 「已有用户数据」判据:settings.json 存在(存过设置即生成),或 kedai.db 里有
/// 非内置角色 / 任何会话(排除桌面版首启自动建库留下的空壳)。
pub fn dir_has_user_data(dir: &Path) -> bool {
    if dir.join("settings.json").is_file() {
        return true;
    }
    let db = dir.join("kedai.db");
    if !db.is_file() {
        return false;
    }
    let Ok(conn) = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return false;
    };
    let has = |sql: &str| -> bool {
        conn.query_row(sql, [], |row| row.get::<_, bool>(0))
            .unwrap_or(false)
    };
    // 表可能尚不存在(全新库):查询失败按 false 处理
    has("SELECT EXISTS(SELECT 1 FROM characters WHERE id <> 'builtin-system')")
        || has("SELECT EXISTS(SELECT 1 FROM sessions)")
}

/// DB-7:检测「另一套数据目录」是否也存在且有用户数据(双库分叉的可见性缺口)。
///
/// 背景:数据目录解析已在 2026-09 统一(`DATA_DIR` > `%APPDATA%` 有数据 > 项目根 `data/`),
/// 但**选中的那套之外**如果还有另一套带用户数据的库,当前实现完全静默——用户只会看到
/// 「聊天记录没了」,日志里也没有任何线索。本函数只做检测与回报,不改选择结果。
///
/// 返回 `(路径, 判据说明)` 列表:只包含「存在且确有用户数据」且**不等于**所选目录的候选。
/// 纯函数(不做 IO 之外的副作用,不打印),便于单测直接给路径。
pub fn detect_split_data_dirs(
    selected: &Path,
    candidates: &[PathBuf],
) -> Vec<(PathBuf, &'static str)> {
    let mut out = Vec::new();
    for dir in candidates {
        // 与所选目录是同一个物理位置 → 不是分叉(比较前统一成分量化的规范形态)
        if same_dir(selected, dir) {
            continue;
        }
        if !dir.is_dir() {
            continue;
        }
        // 已迁移走的旧目录不再算分叉:选择数据位置后旧数据仍在(复制语义),
        // 但用户已明确切走,再提示「两套库」会变成噪音。
        if data_location::has_migrated_marker(dir) {
            continue;
        }
        let has_settings = dir.join("settings.json").is_file();
        let has_db = dir.join("kedai.db").is_file();
        if !has_settings && !has_db {
            continue;
        }
        // 有库无数据(空壳)不算分叉——与 dir_has_user_data 同判据,避免首启空壳误报
        if !dir_has_user_data(dir) {
            continue;
        }
        // 判据文案按**实际存在的文件**拼:只有 settings.json 时不能谎称还有数据库。
        let evidence = if has_settings && has_db {
            "settings.json + 数据库"
        } else if has_settings {
            "settings.json"
        } else {
            "数据库（含角色或会话）"
        };
        out.push((dir.clone(), evidence));
    }
    out
}

/// DB-7:按当前环境给出「另一套可能的数据目录」候选(供启动期双库检测使用)。
///
/// 顺序与解析顺序一致:`%APPDATA%\io.moritavern.client\data`、只读探测历史 `%APPDATA%\io.moritavern.client\data`、项目根 `data/`。
/// **不含** `DATA_DIR` 表达的那个(调用方按 selected 自行排除)。
pub fn split_dir_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(appdata) = env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        out.push(
            PathBuf::from(&appdata)
                .join("io.moritavern.client")
                .join("data"),
        );
        out.push(PathBuf::from(appdata).join("com.kedai.app").join("data"));
    }
    out.push(project_root().join("data"));
    out
}

/// 两个路径是否指向同一位置(存在时用 `fs::canonicalize` 规范化;失败则按字面比较)。
fn same_dir(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// 数据目录解析结果(纯计算,不做 IO):供 `from_env` 与单测共用。
struct DataLayout {
    data_root: Option<PathBuf>,
    data_dir: PathBuf,
    images_dir: PathBuf,
    imports_dir: PathBuf,
    pending: bool,
    managed: bool,
    error: Option<String>,
}

/// 按优先级解析:
/// 1. `KEDAI_DATA_ROOT`(显式根,测试/运维)→ 根模式,不弹窗;
/// 2. `DATA_DIR`(显式数据目录,既有测试/bench/真实模型隔离实例)→ 旧布局,不弹窗;
/// 3. 指针文件且 `<root>/data` 可用 → 根模式;
/// 4. 指针存在但根不可用 → 回退旧默认(保证服务能启动),标记 pending + error;
/// 5. 无指针 → 旧默认,标记 pending(引导选择)。
fn resolve_data_layout(
    env_root: Option<PathBuf>,
    env_data_dir: Option<PathBuf>,
    pointer: Option<DataLocationPointer>,
    project_root: &Path,
    canonical: Option<PathBuf>,
) -> DataLayout {
    let legacy_dir = || {
        canonical
            .clone()
            .unwrap_or_else(|| project_root.join("data"))
    };
    let legacy = |data_dir: PathBuf| DataLayout {
        data_root: None,
        images_dir: data_dir.join("images"),
        imports_dir: data_dir.join("imports"),
        data_dir,
        pending: false,
        managed: false,
        error: None,
    };
    if let Some(root) = env_root {
        let p = data_location::derived_paths(&root);
        return DataLayout {
            data_root: Some(root),
            data_dir: p.data_dir,
            images_dir: p.images_dir,
            imports_dir: p.imports_dir,
            pending: false,
            managed: false,
            error: None,
        };
    }
    if let Some(dir) = env_data_dir {
        return legacy(dir);
    }
    match pointer {
        Some(p) if data_location::pointer_usable(&p.root) => {
            let d = data_location::derived_paths(&p.root);
            DataLayout {
                data_root: Some(p.root),
                data_dir: d.data_dir,
                images_dir: d.images_dir,
                imports_dir: d.imports_dir,
                pending: false,
                managed: true,
                error: None,
            }
        }
        Some(p) => {
            let error = format!(
                "数据位置不可用:{} 不存在或缺少 data 子目录,请重新选择数据盘符",
                p.root.display()
            );
            DataLayout {
                pending: true,
                managed: true,
                error: Some(error),
                ..legacy(legacy_dir())
            }
        }
        None => DataLayout {
            pending: true,
            managed: true,
            ..legacy(legacy_dir())
        },
    }
}

/// 最小 AppConfig(仅供测试:不读环境变量,避免受本机 .env 与用户数据目录影响)。
/// 设置加载/保存类测试共用同一份字面量,避免多处复制漂移。
#[cfg(test)]
pub(crate) fn test_config() -> AppConfig {
    AppConfig {
        host: "127.0.0.1".into(),
        port: 0,
        data_dir: std::env::temp_dir(),
        data_root: None,
        images_dir: std::env::temp_dir().join("kedai-test-images"),
        imports_dir: std::env::temp_dir().join("kedai-test-imports"),
        data_location_pointer: None,
        data_location_pending: false,
        data_location_managed: false,
        data_location_error: None,
        log_dir: std::env::temp_dir(),
        web_dist: None,
        connector: "mock".into(),
        openai_base_url: "https://example.com/v1".into(),
        openai_api_key: String::new(),
        openai_model: "test-model".into(),
        default_temperature: 0.8,
        default_top_p: 0.9,
        default_max_tokens: 1024,
        default_max_context_tokens: 65_536,
        log_level: "info".into(),
        api_token: "test-token".into(),
        auth_required: false,
        api_token_injected: true,
        allow_remote: false,
        bootstrap_enabled: true,
        strict_client_header: false,
    }
}

pub const EXTENSION_PRIVATE_NAME: &str = "mori-extensions-v1";
/// 本机在确认恢复后生成。只用于区分同源页面下的草稿、授权等浏览器存储。
pub const LIBRARY_SCOPE_FILE: &str = ".mori-library-id";

/// 以资料目录的同级位置隔离扩展。显式 DATA_DIR 可以是任意目录名，同父多库不能共用。
pub(crate) fn extension_private_dir_for(data: &Path) -> Result<PathBuf, String> {
    use std::path::Component;
    if !data.is_absolute()
        || data
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err("请先指定绝对资料库位置。".into());
    }
    let parent = data.parent().ok_or("资料库不能直接使用磁盘根目录。")?;
    let name = data.file_name().ok_or("资料库缺少目录名。")?;
    let text = name.to_string_lossy().to_ascii_lowercase();
    if text == EXTENSION_PRIVATE_NAME || text.ends_with(".mori-extensions-v1") {
        return Err("资料目录不能与插件私有目录重叠。".into());
    }
    let private = if name == "data" || (cfg!(windows) && text == "data") {
        parent.join(EXTENSION_PRIVATE_NAME)
    } else {
        let mut dir = std::ffi::OsString::from(".");
        dir.push(name);
        dir.push(".mori-extensions-v1");
        parent.join(dir)
    };
    for path in [data, private.as_path()] {
        match path.symlink_metadata() {
            Ok(meta) if meta.is_dir() => (),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err("资料库或插件私有目录不是有效的独立文件夹。".into()),
        }
    }
    Ok(private)
}

impl AppConfig {
    /// 纯位置查询，不创建目录。备份、恢复及同步只处理 data_dir 中的资料。
    pub fn extension_private_dir(&self) -> Result<PathBuf, String> {
        extension_private_dir_for(&self.data_dir)
    }

    pub fn from_env() -> Self {
        let _ = dotenvy::dotenv(); // 向上搜索 .env(默认从 cwd 开始)

        let root = project_root();
        // 数据目录解析顺序(2026-11 盘符选择批次):
        //   KEDAI_DATA_ROOT > DATA_DIR > 指针文件 > 旧默认(APPDATA 有数据 > 项目根 data)。
        // 前两者是显式覆盖(测试/bench/真实模型隔离实例),不弹引导;指针是用户在
        // 首启教程/强制弹窗里的选择;无指针时服务仍要能启动,故沿用旧默认并标记 pending。
        let env_root = env_str("KEDAI_DATA_ROOT").map(|d| absolutize(Path::new(&d), &root));
        let env_data_dir = env_str("DATA_DIR").map(|d| absolutize(Path::new(&d), &root));
        let layout = resolve_data_layout(
            env_root,
            env_data_dir,
            data_location::read_pointer(),
            &root,
            canonical_user_data_dir(),
        );
        let DataLayout {
            data_root,
            data_dir,
            images_dir,
            imports_dir,
            pending: data_location_pending,
            managed: data_location_managed,
            error: data_location_error,
        } = layout;
        // LOG_DIR 支持环境变量(Tauri 桌面场景注入,避免写入不可写的安装目录);缺省与 data 同级
        let log_dir = match env_str("LOG_DIR") {
            Some(d) => absolutize(Path::new(&d), &root),
            None => root.join("logs"),
        };
        let web_dist = env_str("KEDAI_WEB_DIST").map(|d| absolutize(Path::new(&d), &root));

        let base_url =
            env_str("OPENAI_BASE_URL").unwrap_or_else(|| "https://api.openai.com/v1".to_string());
        let base_url = base_url.trim_end_matches('/').to_string();

        let connector = env_str("CONNECTOR").unwrap_or_else(|| "openai-compatible".into());
        let connector = if connector == "openai-compatible" || connector == "mock" {
            connector
        } else {
            "mock".into() // 未知回退 mock
        };

        let temperature = env_str("DEFAULT_TEMPERATURE")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.8);
        let top_p = env_str("DEFAULT_TOP_P")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.9);
        let max_tokens = env_str("DEFAULT_MAX_TOKENS")
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|v| (1..=131_072).contains(v))
            .unwrap_or(1024);
        let max_context = env_str("DEFAULT_MAX_CONTEXT_TOKENS")
            .and_then(|v| v.parse::<u32>().ok())
            // 上下文窗口范围:最低 64K,上限 1M
            .filter(|v| (65_536..=1_048_576).contains(v))
            .unwrap_or(65_536);
        let port = env_str("PORT")
            .and_then(|v| v.parse::<u16>().ok())
            .unwrap_or(3001);

        let host = env_str("HOST").unwrap_or_else(|| "127.0.0.1".into());
        let allow_remote = matches!(
            env_str("KEDAI_ALLOW_REMOTE").as_deref(),
            Some("1") | Some("true")
        );
        let strict_client_header = matches!(
            env_str("KEDAI_STRICT_CLIENT_HEADER").as_deref(),
            Some("1") | Some("true")
        );
        let loopback = matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1");
        let injected_token = env_str("KEDAI_API_TOKEN");
        let api_token = injected_token.clone().unwrap_or_else(|| {
            format!(
                "{}{}",
                uuid::Uuid::new_v4().simple(),
                uuid::Uuid::new_v4().simple()
            )
        });

        AppConfig {
            host,
            port,
            data_dir,
            data_root,
            images_dir,
            imports_dir,
            data_location_pointer: data_location::pointer_path(),
            data_location_pending,
            data_location_managed,
            data_location_error,
            log_dir,
            web_dist,
            connector,
            openai_base_url: base_url,
            openai_api_key: env_str("OPENAI_API_KEY").unwrap_or_default(),
            openai_model: env_str("OPENAI_MODEL").unwrap_or_else(|| "gpt-4o-mini".into()),
            default_temperature: temperature,
            default_top_p: top_p,
            default_max_tokens: max_tokens,
            default_max_context_tokens: max_context,
            log_level: env_str("LOG_LEVEL").unwrap_or_else(|| "info".into()),
            api_token,
            auth_required: true,
            api_token_injected: injected_token.is_some(),
            allow_remote,
            bootstrap_enabled: loopback,
            strict_client_header,
        }
    }
}

fn absolutize(p: &Path, root: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        root.join(p)
    }
}

/// 单元测试迁/放在独立文件:`config_tests.rs` 不计 check-file-size 的 ratchet。
#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
