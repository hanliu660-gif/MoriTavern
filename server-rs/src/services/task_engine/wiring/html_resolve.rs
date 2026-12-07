use super::{JS_EXTENSIONS, MAX_SCAN_BYTES, TEXT_EXTENSIONS};
use std::path::{Component, Path, PathBuf};

/// 去掉 HTML 注释(避免注释里的 `<script src>` 被当成真实引用)。
pub(crate) fn strip_html_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 4..];
        if let Some(end) = after.find("-->") {
            rest = &after[end + 3..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// 提取 `<script type="module">` 的内联正文(不含带 `src` 的外链脚本)。
pub(crate) fn html_inline_modules(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find("<script") {
        let open = pos + rel;
        let Some(tag_end_rel) = lower[open..].find('>') else {
            break;
        };
        let tag_end = open + tag_end_rel;
        let attrs = &lower[open..tag_end];
        let close = find_case_insensitive(&lower, tag_end + 1, "</script>");
        let Some(close) = close else {
            break;
        };
        let is_module = attr_value(attrs, "type").is_some_and(|v| v.trim() == "module");
        let has_src = attr_value(attrs, "src").is_some();
        if is_module && !has_src {
            out.push(text[tag_end + 1..close].to_string());
        }
        pos = close + "</script>".len();
    }
    out
}

/// 提取 HTML 里指向本地文件的 `script[src]` / `link[href]` / `img[src]`。
pub(crate) fn html_local_refs(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut pos = 0;
    while let Some(rel) = lower[pos..].find('<') {
        let open = pos + rel;
        let Some(tag_end_rel) = lower[open..].find('>') else {
            break;
        };
        let tag_end = open + tag_end_rel;
        let tag = &lower[open..tag_end];
        let name = tag
            .trim_start_matches('<')
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_end_matches('/');
        let value = match name {
            "script" => attr_value(tag, "src"),
            "link" => attr_value(tag, "href"),
            "img" => attr_value(tag, "src"),
            "source" => attr_value(tag, "src"),
            _ => None,
        };
        if let Some(v) = value {
            let v = v.trim();
            if is_local_ref(v) && !out.iter().any(|x: &String| x == v) {
                out.push(v.to_string());
            }
        }
        pos = tag_end + 1;
    }
    out
}

pub(crate) fn attr_value(tag: &str, attr: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut search = 0;
    while let Some(pos) = lower[search..].find(attr) {
        let abs = search + pos;
        let before = lower[..abs].chars().last();
        let after = lower[abs + attr.len()..].trim_start();
        let boundary_ok = before.is_none_or(|c| c.is_whitespace());
        if boundary_ok {
            if let Some(rest) = after.strip_prefix('=') {
                let rest = rest.trim_start();
                let quote = rest.chars().next()?;
                if quote == '"' || quote == '\'' {
                    let body = take_quoted_body(&rest[1..], quote);
                    return Some(body);
                }
                let end = rest
                    .find(|c: char| c.is_whitespace() || c == '>')
                    .unwrap_or(rest.len());
                return Some(rest[..end].to_string());
            }
        }
        search = abs + attr.len();
    }
    None
}

pub(super) fn find_case_insensitive(haystack: &str, from: usize, needle: &str) -> Option<usize> {
    if from > haystack.len() {
        return None;
    }
    haystack[from..].find(needle).map(|p| from + p)
}

pub(crate) fn is_local_ref(value: &str) -> bool {
    let v = value.trim();
    if v.is_empty()
        || v.starts_with("http://")
        || v.starts_with("https://")
        || v.starts_with("//")
        || v.starts_with("data:")
        || v.starts_with("blob:")
        || v.starts_with('#')
        || v.starts_with("javascript:")
    {
        return false;
    }
    true
}

pub(crate) fn is_relative_spec(spec: &str) -> bool {
    spec.starts_with("./") || spec.starts_with("../")
}

pub(super) fn is_js_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx"
    )
}

pub(super) fn is_html_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "html" | "htm"
    )
}

pub(crate) fn read_text(path: &Path) -> Option<String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !TEXT_EXTENSIONS.contains(&ext.as_str()) {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_SCAN_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

pub(super) fn resolve_module(workspace: &Path, from_file: &Path, spec: &str) -> Option<PathBuf> {
    if !is_relative_spec(spec) {
        return None;
    }
    // 构建工具常见的 `?v=1` / `#hash` 只影响请求,不影响磁盘文件。
    let spec = spec.split(['?', '#']).next().unwrap_or(spec);
    let base = normalize_path(&from_file.parent()?.join(spec));
    if !path_within(workspace, &base) {
        return None;
    }
    let mut candidates = Vec::new();
    if base.extension().is_some() {
        candidates.push(base.clone());
    } else {
        candidates.push(base.clone());
        for ext in JS_EXTENSIONS {
            candidates.push(base.with_extension(ext));
        }
        candidates.push(base.with_extension("json"));
        for ext in JS_EXTENSIONS {
            candidates.push(base.join(format!("index.{ext}")));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

pub(super) fn resolve_ref(workspace: &Path, from_file: &Path, reference: &str) -> Option<PathBuf> {
    let trimmed = reference.trim();
    // 根相对路径(`/parts/a.js`)按工作区根解析;`./`/`../`/裸路径按引用文件所在目录。
    let root_relative = trimmed.starts_with('/') && !trimmed.starts_with("//");
    let raw = trimmed
        .trim_start_matches('/')
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .replace('\\', "/");
    if raw.is_empty() {
        return None;
    }
    let base = if root_relative {
        normalize_path(&workspace.join(&raw))
    } else {
        normalize_path(&from_file.parent()?.join(&raw))
    };
    let base = if path_within(workspace, &base) {
        base
    } else {
        normalize_path(&workspace.join(&raw))
    };
    if !path_within(workspace, &base) {
        return None;
    }
    if base.is_file() {
        return Some(base);
    }
    if base.extension().is_none() {
        for ext in ["html", "htm", "js", "mjs", "css", "json"] {
            let candidate = base.with_extension(ext);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub(super) fn rel_of(workspace: &Path, path: &Path) -> String {
    path.strip_prefix(workspace)
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|_| path.to_string_lossy().replace('\\', "/"))
}

pub(super) fn path_within(workspace: &Path, path: &Path) -> bool {
    let ws = normalize_path(workspace);
    let p = normalize_path(path);
    p.starts_with(&ws)
}

pub(super) fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub(super) fn take_quoted_body(after_quote: &str, quote: char) -> String {
    let mut out = String::new();
    let mut escaped = false;
    for c in after_quote.chars() {
        if escaped {
            out.push(c);
            escaped = false;
            continue;
        }
        if c == '\\' {
            escaped = true;
            continue;
        }
        if c == quote {
            break;
        }
        out.push(c);
    }
    out
}
