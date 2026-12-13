// 路由子模块共享的响应工具(自 api/mod.rs 迁入,路径经 mod.rs 再导出保持不变)
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response, Sse};

/// 便捷:带状态码的 JSON 响应(各路由子模块 use super::WithStatus)
pub trait WithStatus {
    fn with_status(self, code: StatusCode) -> Response;
}

impl WithStatus for Response {
    fn with_status(mut self, code: StatusCode) -> Response {
        *self.status_mut() = code;
        self
    }
}

/// db_err 对外稳定文案:DB 失败属服务端内部错误,原文(可能是 SQLite 报错、
/// 含盘符路径的 IO 错误、连接池状态)只写日志,不进响应体。
pub(crate) const DB_ERR_USER_MESSAGE: &str = "数据库操作失败,详情见服务端日志";

/// DB 阻塞任务失败统一 500 响应(2026-08 DB 并发改造:
/// spawn_blocking JoinError / 连接池错误 / 服务内 String 错误);
/// 带结构化错误码 code: "DB"(见 errors.rs)。
///
/// **泄露收敛(2026-09-15,批次 1)**:入参 `e` 是内部错误串,此前直接放进 JSON
/// `error` 字段返回给用户——SQLite 原文与本地盘符路径会随之泄露到前端(前端
/// client.ts 对 code=DB 本就统一提示「服务端错误,请查看日志」,原文对用户无价值)。
/// 现改为 `tracing::error!` 记原文 + 固定文案出口;调用方无需改动(签名不变)。
pub(crate) fn db_err(e: &str) -> Response {
    tracing::error!(error = %e, "数据库操作失败");
    super::err_with_code(
        super::ErrorCode::Db,
        DB_ERR_USER_MESSAGE,
        StatusCode::INTERNAL_SERVER_ERROR,
    )
}

/// SSE 响应统一装配(单点):KeepAlive 30s + `Cache-Control: no-cache, no-transform`。
///
/// **收敛背景(2026-09-14)**:`/api/chat/send`(api/chat.rs)与 `/api/tasks/events`
/// (api/tasks.rs)此前各自逐行复制这段装配。两处必须一致——`no-transform` 防中间层
/// 缓冲/压缩破坏 SSE 分帧,KeepAlive 防长空闲被代理断开;任何一处漏配都会出现
/// 「任务流正常但聊天流卡住」这类难查的不对称故障。故收敛为单点。
///
/// 入参为**已构造好的事件流**,调用方只负责产生事件(两种流的产生方式不同:
/// chat 是 mpsc 接收、tasks 是 broadcast 订阅并处理 Lagged),装配本身不再重复。
pub(crate) fn sse_response<S>(stream: S) -> Response
where
    S: futures::Stream<Item = Result<axum::response::sse::Event, std::convert::Infallible>>
        + Send
        + 'static,
{
    let mut response = Sse::new(stream)
        .keep_alive(
            axum::response::sse::KeepAlive::new().interval(std::time::Duration::from_secs(30)),
        )
        .into_response();
    response.headers_mut().insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-cache, no-transform"),
    );
    response
}

/// 清洗导出文件名（保留中文/Unicode，剔除路径分隔符与 Windows/Unix 非法字符）。
pub(crate) fn sanitize_export_filename(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() || trimmed.chars().all(|c| c == '_') {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

/// RFC 5987 标准 `Content-Disposition: attachment` 构造器：
/// 同时下发 ASCII 兜底 `filename="..."` 与完整 UTF-8 百分号编码 `filename*=UTF-8''...`，
/// 解决中文角色卡/世界书/预设名被洗成 `____.png` 或退化成 UUID 的问题。
pub(crate) fn content_disposition_attachment(name: &str) -> String {
    let safe = sanitize_export_filename(name, "export");
    let mut ascii = String::with_capacity(safe.len());
    let mut enc = String::with_capacity(safe.len() * 2);
    for b in safe.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_') {
            ascii.push(b as char);
            enc.push(b as char);
        } else {
            ascii.push('_');
            enc.push_str(&format!("%{b:02X}"));
        }
    }
    // 纯中文名洗完后 stem 全是 `_`，ASCII 兜底改用 `export.<ext>`，真实中文名仍由 filename*= 完整保留
    let ascii_fallback = match ascii.rsplit_once('.') {
        Some((stem, ext)) if stem.trim_matches('_').is_empty() && !ext.is_empty() => {
            format!("export.{ext}")
        }
        None if ascii.trim_matches('_').is_empty() => "export".to_string(),
        _ => ascii,
    };
    format!("attachment; filename=\"{ascii_fallback}\"; filename*=UTF-8''{enc}")
}

#[cfg(test)]
mod tests {
    use super::{content_disposition_attachment, sanitize_export_filename};

    #[test]
    fn rfc5987_preserves_cjk_filename_with_clean_ascii_fallback() {
        let disp = content_disposition_attachment("矢车菊堕落记.png");
        assert!(disp.starts_with("attachment; filename=\"export.png\"; filename*=UTF-8''"));
        assert!(disp.contains(".png"));
        assert!(disp.contains("%E7%9F%A2"));
    }

    #[test]
    fn rfc5987_keeps_ascii_and_sanitizes_illegal_chars() {
        assert_eq!(
            sanitize_export_filename("a/b:c*d?.json", "x.json"),
            "a_b_c_d_.json"
        );
        let disp = content_disposition_attachment("preset-v1.2.json");
        assert_eq!(
            disp,
            "attachment; filename=\"preset-v1.2.json\"; filename*=UTF-8''preset-v1.2.json"
        );
    }
}
