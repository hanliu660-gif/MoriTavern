//! 仅限本机。手动导出独立检查资料布局，导出与恢复通过活动锁独占，自动备份遇忙延后。
use super::*;
use crate::api::{app_state::AppState, json_body::JsonBody, validation};
use crate::services::secret_store;
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::json;
use std::{sync::Arc, time::Duration};

const UNSUPPORTED: &str = "整库备份仅适用于 Linux 本机单数据目录。";
const FAILURE: &str = ".mori-restore-failed";
const ERR_AUTO: &str = "无法安全保存自动备份口令，已停止本次操作。";
const DAY: i64 = 86400;
const KEEP: usize = 3;
const PREFIX: &str = "auto-";

pub(crate) fn router() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/library/status", get(status))
        .route("/api/library/export", post(export))
        .route("/api/library/auto", post(automatic))
        .route("/api/library/download", post(download))
        .layer(DefaultBodyLimit::max(4096))
        .merge(
            Router::new()
                .route("/api/library/restore", post(restore))
                .layer(DefaultBodyLimit::max(LIMIT + 4096)),
        )
}

fn supported(s: &AppState) -> bool {
    let c = &s.config;
    cfg!(target_os = "linux")
        && matches!(c.host.as_str(), "localhost" | "127.0.0.1" | "::1")
        && c.images_dir.starts_with(&c.data_dir)
        && c.imports_dir.starts_with(&c.data_dir)
        && c.data_dir.symlink_metadata().is_ok_and(|m| m.is_dir())
}

// 核对 Android 手动导出条件。自动备份与旧备份下载仍走 supported。
#[cfg(any(target_os = "android", test))]
pub(super) fn android_status(c: &crate::config::AppConfig) -> Option<serde_json::Value> {
    if !matches!(c.host.as_str(), "localhost" | "127.0.0.1" | "::1") {
        return None;
    }
    let meta = c.data_dir.symlink_metadata().ok()?;
    if !meta.is_dir() || meta.permissions().readonly() {
        return None;
    }
    // 分区存储的权限位不代表应用可写。只新建、删除自己的空文件，walk 会忽略它。
    let probe = c
        .data_dir
        .join(format!(".mori-probe-{}", uuid::Uuid::new_v4()));
    drop(fs::File::create_new(&probe).ok()?);
    fs::remove_file(&probe).ok()?;
    let external =
        !c.images_dir.starts_with(&c.data_dir) || !c.imports_dir.starts_with(&c.data_dir);
    Some(
        json!({"supported":true,"native_download":true,"external_dirs":external,
        "enabled":false,"items":[]}),
    )
}

async fn run<F>(s: Arc<AppState>, action: F) -> Response
where
    F: FnOnce(&AppState, &Path) -> Result<Response> + Send + 'static,
{
    if !supported(&s) {
        return validation(UNSUPPORTED);
    }
    run_blocking(s, action).await
}

async fn run_blocking<F>(s: Arc<AppState>, action: F) -> Response
where
    F: FnOnce(&AppState, &Path) -> Result<Response> + Send + 'static,
{
    match crate::models::data_activity::spawn_blocking(move || action(&s, &s.config.data_dir)).await
    {
        Ok(Ok(mut r)) => {
            r.headers_mut().insert(
                "cache-control",
                axum::http::HeaderValue::from_static("no-store"),
            );
            r
        }
        Ok(Err(e)) => validation(e),
        Err(_) => validation(IO),
    }
}

#[derive(Deserialize)]
struct Export {
    pass: String,
    #[cfg(target_os = "android")]
    destination: Option<String>,
}
fn check_pass(pass: &str) -> Result<()> {
    if pass.trim().chars().count() < 10 || pass.len() > 512 {
        return Err("请设置至少 10 个字符的口令，最多 512 字节。");
    }
    Ok(())
}
#[cfg(not(target_os = "android"))]
async fn export(State(s): State<Arc<AppState>>, JsonBody(req): JsonBody<Export>) -> Response {
    run_blocking(s, move |s, _| {
        check_pass(&req.pass)?;
        let _lease = s.db.data_activity.begin_move().map_err(|_| LOCKED)?;
        Ok(create_manual(&s.config, req.pass.as_bytes())?.into_response())
    })
    .await
}

#[cfg(any(target_os = "android", test))]
pub(super) fn android_export(
    c: &crate::config::AppConfig,
    pass: &str,
    destination: Option<&str>,
    updates_dir: &str,
    save: impl FnOnce(&str, &str) -> std::result::Result<String, String>,
) -> Result<serde_json::Value> {
    if destination != Some("downloads") {
        return Err("请将加密备份保存到下载目录。");
    }
    check_pass(pass)?;
    android_status(c).ok_or("仅可在本机导出可写的主资料库。")?;
    // get_update_cache_dir 返回应用私有 cache/updates；Scratch 在其同级新建独占目录。
    let cache = Path::new(updates_dir);
    if !cache.is_absolute() || !cache.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err("无法访问应用私有缓存目录。");
    }
    let temp = Scratch::new(cache)?;
    let name = format!(
        "MoriTavern-{}.mori",
        chrono::Utc::now().format("%Y%m%d-%H%M%S")
    );
    let path = temp.path().join(&name);
    write_new(&path, &create_in(&c.data_dir, pass.as_bytes(), &temp)?)?;
    let location = save(&name, path.to_str().ok_or(IO)?)
        .map_err(|_| "无法保存加密备份。请检查下载目录和可用空间。")?;
    let file_name = location
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .ok_or(IO)?;
    Ok(json!({"ok":true,"location":location,"file_name":file_name}))
}

#[cfg(target_os = "android")]
async fn export(State(s): State<Arc<AppState>>, JsonBody(req): JsonBody<Export>) -> Response {
    use crate::services::native_bridge_android::{get_update_cache_dir, save_file_to_downloads};
    run_blocking(s, move |s, _| {
        let _lease = s.db.data_activity.begin_move().map_err(|_| LOCKED)?;
        let cache = get_update_cache_dir().map_err(|_| "无法访问应用私有缓存目录。")?;
        Ok(Json(android_export(
            &s.config,
            &req.pass,
            req.destination.as_deref(),
            &cache,
            save_file_to_downloads,
        )?)
        .into_response())
    })
    .await
}

#[derive(Deserialize)]
struct Restore {
    pass: String,
    confirm: bool,
    preview: Option<String>,
    restore_mode: Option<String>,
}
async fn restore(State(s): State<Arc<AppState>>, body: Bytes) -> Response {
    run_blocking(s, move |s, root| {
        // 前 4 字节给出 UTF-8 元数据长度。口令不进 URL、文件名或响应。
        let n = u32::from_le_bytes(body.get(..4).ok_or(INVALID)?.try_into().map_err(|_| INVALID)?) as usize;
        if n > 4092 || body.len() < n + 4 {
            return Err(INVALID);
        }
        let req: Restore = serde_json::from_slice(&body[4..4 + n]).map_err(|_| INVALID)?;
        let bytes = &body[4 + n..];
        let lock = s.db.data_activity.begin_move().map_err(|_|LOCKED)?;
        let status=capabilities(&s.config);
        if status["restore_supported"]!=true{return Err("当前资料位置不支持恢复，请先核对本机的资料位置。")}
        let mode=status["restore_mode"].as_str().ok_or(INVALID)?;
        if req.restore_mode.as_deref().is_some_and(|v|v!=mode)
            || (mode=="new_root" && req.confirm && req.restore_mode.is_none()){
            return Err("恢复方式已变化，请重新预览。")
        }
        let mut fingerprint=Sha256::new();
        if mode=="new_root"{
            fingerprint.update(b"new_root:");
            fingerprint.update(root.to_string_lossy().as_bytes());
        }
        fingerprint.update(bytes);
        let preview=format!("{:x}",fingerprint.finalize());
        if req.confirm && req.preview.as_deref()!=Some(preview.as_str()){
            return Err("文件已变化，请重新预览。")
        }
        let response=|report:&Report|json!({"preview":preview,"report":report,"restart":req.confirm,"restore_mode":mode});
        let response=match mode{
            "inline"=>{
                let stage=unpack(root,bytes,req.pass.as_bytes())?;
                let reply=response(&stage.report);
                if req.confirm{prepare(root,stage)?;}
                reply
            }
            #[cfg(not(target_os="android"))]
            "new_root"=>{
                let stage=new_root::stage(&s.config,bytes,req.pass.as_bytes())?;
                let reply=response(&stage.report);
                if req.confirm{new_root::schedule(&s.config,stage)?;}
                reply
            }
            _=>return Err(INVALID)
        };
        if req.confirm{lock.commit();}
        Ok(Json(response).into_response())
    })
    .await
}

pub(super) fn flag_failure(root: &Path) {
    let _ = write_new(&root.join(FAILURE), b"1");
}
fn auto_dir(root: &Path, create: bool) -> Result<PathBuf> {
    let dir = root.join(AUTO);
    match dir.symlink_metadata() {
        Ok(m) if m.is_dir() => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if create {
                private_dir(&dir)?;
            }
        }
        _ => return Err(IO),
    }
    Ok(dir)
}

fn stamp(name: &str) -> Option<i64> {
    let (time, id) = name
        .strip_prefix(PREFIX)?
        .strip_suffix(".mori")?
        .split_once('-')?;
    if time.len() != 10
        || !time.bytes().all(|v| v.is_ascii_digit())
        || uuid::Uuid::parse_str(id).ok()?.to_string() != id
    {
        return None;
    }
    time.parse().ok()
}
pub(super) fn valid_auto(name: &str) -> bool {
    stamp(name).is_some()
}

#[derive(Serialize)]
struct Saved {
    name: String,
    created: i64,
    bytes: u64,
}
fn list(dir: &Path) -> Result<Vec<Saved>> {
    let mut entries = Vec::new();
    if !dir.try_exists().map_err(|_| IO)? {
        return Ok(entries);
    }
    for entry in fs::read_dir(dir).map_err(|_| IO)? {
        let f = entry.map_err(|_| IO)?;
        let name = f.file_name().to_string_lossy().into_owned();
        let Some(created) = stamp(&name) else {
            continue;
        };
        let m = f.metadata().map_err(|_| IO)?;
        if !m.is_file() || m.len() < 52 {
            continue;
        }
        let mut magic = [0; 8];
        if fs::File::open(f.path())
            .and_then(|mut file| file.read_exact(&mut magic))
            .is_err()
            || &magic != b"MORILIB1"
        {
            continue;
        }
        entries.push(Saved {
            name,
            created,
            bytes: m.len(),
        });
    }
    entries.sort_by_key(|i| std::cmp::Reverse(i.created));
    Ok(entries)
}
fn save(dir: &Path, bytes: &[u8], now: i64) -> Result<()> {
    let path = dir.join(format!("{PREFIX}{now}-{}.mori", uuid::Uuid::new_v4()));
    let tmp = dir.join(format!(".tmp-{}", uuid::Uuid::new_v4()));
    let result = write_new(&tmp, bytes).and_then(|_| fs::hard_link(&tmp, &path).map_err(|_| IO));
    let _ = fs::remove_file(tmp);
    result?;
    // 先落盘再只轮换本功能创建的归档。手动下载和未知文件不在清理范围。
    for old in list(dir)?.iter().skip(KEEP) {
        fs::remove_file(dir.join(&old.name)).map_err(|_| IO)?;
    }
    Ok(())
}

fn report(root: &Path, mut status: serde_json::Value) -> Result<Response> {
    let dir = auto_dir(root, false)?;
    status["enabled"] = json!(dir.join("enabled").is_file());
    status["failed"] = json!(root.join(FAILURE).exists());
    status["auto_failed"] = json!(dir.join("failed").exists());
    status["items"] = json!(list(&dir)?);
    Ok(Json(status).into_response())
}

#[cfg(any(target_os = "android", test))]
pub(super) fn android_capabilities(c: &crate::config::AppConfig) -> serde_json::Value {
    let mut status = android_status(c).unwrap_or_else(|| json!({"supported":false}));
    let can_export = status["supported"] == true;
    status["manual_export_supported"] = json!(can_export);
    status["manual_export_reason"] = json!(if can_export {
        ""
    } else {
        "仅能从本机可写的主资料库导出。"
    });
    let inline = can_export
        && c.data_root.is_none()
        && c.data_dir.is_absolute()
        && c.data_dir.file_name().is_some_and(|name| name == "data")
        && c.images_dir == c.data_dir.join("images")
        && c.imports_dir == c.data_dir.join("imports")
        && c.data_dir
            .parent()
            .is_some_and(|p| p.symlink_metadata().is_ok_and(|m| m.is_dir()));
    status["restore_supported"] = json!(inline);
    if inline {
        status["restore_mode"] = json!("inline");
    }
    status["restore_reason"] = json!(if inline {
        ""
    } else {
        "只可在本机的应用内资料库恢复，请先核对图片和导入目录。"
    });
    status["auto_supported"] = json!(false);
    status["auto_reason"] = json!("当前设备仅支持手动备份。");
    status["external_dirs"] =
        json!(!c.images_dir.starts_with(&c.data_dir) || !c.imports_dir.starts_with(&c.data_dir));
    status["includes_external_dirs"] = json!(false);
    status
}

fn capabilities(c: &crate::config::AppConfig) -> serde_json::Value {
    #[cfg(target_os = "android")]
    {
        android_capabilities(c)
    }
    #[cfg(not(target_os = "android"))]
    {
        manual::desktop_status(c, manual::Platform::current())
    }
}

async fn status(State(s): State<Arc<AppState>>) -> Response {
    run_blocking(s, |s, root| {
        let mut status = capabilities(&s.config);
        status["failed"] = json!(root.join(FAILURE).exists());
        if supported(s) {
            report(root, status)
        } else {
            Ok(Json(status).into_response())
        }
    })
    .await
}
#[derive(Deserialize)]
struct Auto {
    enabled: bool,
    pass: Option<String>,
}
async fn automatic(State(s): State<Arc<AppState>>, JsonBody(req): JsonBody<Auto>) -> Response {
    run(s, move |s, root| {
        let _lease = s.db.data_activity.begin_move().map_err(|_| LOCKED)?;
        let dir = auto_dir(root, req.enabled)?;
        let config = dir.join("enabled");
        if req.enabled {
            if config.exists() {
                return Err("已开启自动备份，请刷新状态。");
            }
            let pass = req.pass.ok_or(ERR_AUTO)?;
            check_pass(&pass)?;
            let secret = secret_store::protect(&pass).map_err(|_| ERR_AUTO)?;
            if !secret_store::is_protected(&secret) || secret_store::unprotect(&secret) != pass {
                return Err(ERR_AUTO);
            }
            let data = create(root, pass.as_bytes())?;
            write_new(&config, secret.as_bytes())?;
            if let Err(e) = save(&dir, &data, chrono::Utc::now().timestamp()) {
                let _ = fs::remove_file(config);
                return Err(e);
            }
        } else if config.exists() {
            fs::remove_file(config).map_err(|_| IO)?;
        }
        let _ = fs::remove_file(dir.join("failed"));
        report(root, capabilities(&s.config))
    })
    .await
}

#[derive(Deserialize)]
struct Download {
    name: String,
}
async fn download(State(s): State<Arc<AppState>>, JsonBody(req): JsonBody<Download>) -> Response {
    run(s, move |_, root| {
        let dir = auto_dir(root, false)?;
        if !valid_auto(&req.name) || !list(&dir)?.iter().any(|i| i.name == req.name) {
            return Err(INVALID);
        }
        Ok(read_file(&dir.join(req.name), LIMIT)?.into_response())
    })
    .await
}

fn tick(s: &AppState) -> Result<()> {
    let root = &s.config.data_dir;
    let dir = auto_dir(root, false)?;
    let config = dir.join("enabled");
    if !config.is_file() {
        return Ok(());
    }
    let Ok(_lease) = s.db.data_activity.begin_move() else {
        return Ok(());
    };
    let now = chrono::Utc::now().timestamp();
    if list(&dir)?.first().is_some_and(|a| now - a.created < DAY) {
        return Ok(());
    }
    let secret = String::from_utf8(read_file(&config, 4096)?).map_err(|_| ERR_AUTO)?;
    if !secret_store::is_protected(&secret) {
        return Err(ERR_AUTO);
    }
    let pass = secret_store::unprotect(&secret);
    check_pass(&pass)?;
    save(&dir, &create(root, pass.as_bytes())?, now)?;
    let _ = fs::remove_file(dir.join("failed"));
    Ok(())
}

pub(crate) fn schedule(s: &Arc<AppState>) {
    if !supported(s) {
        return;
    }
    let weak = Arc::downgrade(s);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(300)).await;
            let Some(s) = weak.upgrade() else { break };
            let _ = tokio::task::spawn_blocking(move || {
                if tick(&s).is_err() {
                    if let Ok(d) = auto_dir(&s.config.data_dir, false) {
                        let _ = write_new(&d.join("failed"), b"1");
                    }
                }
            })
            .await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rotate_only_archives_and_keep_unrelated_files() {
        let temp = crate::utils::test_support::TempDataDir::new("rotation");
        let other = temp.join("manual.mori");
        fs::write(&other, b"keep").unwrap();
        let mut bytes = vec![0; 100];
        bytes[..8].copy_from_slice(b"MORILIB1");
        for i in 0..5 {
            save(&temp, &bytes, 1800000000 + i).unwrap();
        }
        let saved = list(&temp).unwrap();
        assert_eq!(saved.len(), 3);
        assert_eq!(saved.last().unwrap().created, 1800000002);
        assert!(other.exists());
        assert!(!valid_auto("../manual.mori"));
    }
}
