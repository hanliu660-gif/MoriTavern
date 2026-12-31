//! Mori Plugin API v1。安装包只在内存中解析。持久层使用固定的本机私有数据库，
//! 用户提供的标识与资料路径永不参与文件系统寻址。
use axum::http::StatusCode;
use serde_json::{json, Value};
use std::path::Path;

mod database;
mod manifest;
mod media;
mod package;
mod policy;
mod runtime;
mod schema;
mod zip;
use schema::*;

#[cfg(test)]
mod tests;

const KIB: usize = 1024;
const MIB: usize = 1024 * KIB;
const HOST: &str = env!("CARGO_PKG_VERSION");
const BUSY: &str = "插件执行繁忙，请稍后再试。";
const STALE: &str = "插件或资料库已变化，请刷新后重试。";
const DISK: &str = "无法读写插件私有数据，请检查资料库位置、权限与剩余空间。";
const INVALID_ZIP: &str = "插件包结构、校验或编码无效，请重新导出。";

#[derive(Debug)]
pub(crate) struct Failure {
    pub status: StatusCode,
    pub message: String,
}
type Result<T> = std::result::Result<T, Failure>;

fn issue(status: StatusCode, message: impl Into<String>) -> Failure {
    Failure {
        status,
        message: message.into(),
    }
}
fn bad(message: impl Into<String>) -> Failure {
    issue(StatusCode::BAD_REQUEST, message)
}
fn quota(message: impl Into<String>) -> Failure {
    issue(StatusCode::PAYLOAD_TOO_LARGE, message)
}
fn stale() -> Failure {
    issue(StatusCode::CONFLICT, STALE)
}
fn disk() -> Failure {
    issue(StatusCode::INTERNAL_SERVER_ERROR, DISK)
}
fn busy() -> Failure {
    issue(StatusCode::TOO_MANY_REQUESTS, BUSY)
}
fn forbid(message: &str) -> Failure {
    issue(StatusCode::FORBIDDEN, message)
}
fn require(ok: bool, message: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(bad(message))
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Operation {
    Library,
    Inspect,
    Pack,
    Install,
    Source,
    Enable,
    Disable,
    Rollback,
    Uninstall,
    Settings,
    SafeMode,
    ExportData,
    Preview,
    Run,
}
impl Operation {
    pub fn offline(self) -> bool {
        matches!(self, Self::Inspect | Self::Pack | Self::Preview)
    }
}

pub(crate) fn handle(op: Operation, root: Option<&Path>, body: &[u8]) -> Result<Value> {
    use Operation::*;
    let v = if op == Library {
        json!({})
    } else {
        parse_unique(body)
            .map_err(|e| bad(format!("请求体不是合法的唯一键 JSON，第 {} 行。", e.line())))?
    };
    match op {
        Inspect => {
            let package = if v.get("files").is_some() {
                fields(&v, &["files"], &[])?;
                package::from_files(&v["files"])?
            } else {
                fields(&v, &["archive"], &[])?;
                package::from_base64(&v["archive"])?
            };
            package.check_syntax()?;
            Ok(package.inspected())
        }
        Pack => {
            fields(&v, &["files"], &[])?;
            let package = package::from_files(&v["files"])?;
            package.check_syntax()?;
            Ok(json!({"digest":package.digest,"archive":encode(&package.archive()?)}))
        }
        Preview => {
            fields(
                &v,
                &["files", "event", "context", "settings", "storage"],
                &[],
            )?;
            let package = package::from_files(&v["files"])?;
            runtime::run(&package, &v, &v["settings"], &v["storage"], "preview", true)
        }
        _ => database::handle(op, root.ok_or_else(disk)?, &v),
    }
}
