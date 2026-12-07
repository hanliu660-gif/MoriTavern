// 交付物的静态接线检查(SKY-1 确定性部分,2026-10-24)。
//
// 为什么需要:2026-10-23 空岛 team 复跑里,总装入口写 `import { buildSubIslands }`,
// 而上游 `part-subislands.js` 只导出 `generateSubIslands/createSubIslands`;模型与
// 审计都靠自由文本发现,直到终审才拦下。同轮 `index.html` 仍是引用 `./src/*.js` 的
// 中间稿,而目标明确要求单文件交付——这两类问题都能在文件落盘后用静态规则判定,
// 不该消耗一整轮审计/补做。
//
// 本模块只做**只读静态检查**:
// - ES module 静态 `import ... from "./x"` 的名字是否真被目标文件导出;
// - 本地相对模块/资源是否存在;
// - 目标要求单文件交付时,声明 HTML 是否仍引用工作区本地资源或相对导入。
//
// 边界:不执行 JS、不解析完整语法、不联网;识别不了的导出形态(CommonJS、动态导出
// 等)宁可跳过名字比对,也不制造假失败。检查项进入 `delivery.content_issues`,
// 由终态门槛降 partial 并在成果卡逐项展示。
use crate::models::ownership::normalize_workspace_rel;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

mod html_resolve;
mod js_parser;
#[cfg(test)]
mod tests;

pub(crate) use html_resolve::{
    attr_value, html_inline_modules, html_local_refs, is_local_ref, is_relative_spec, read_text,
    strip_html_comments,
};
pub(crate) use js_parser::{parse_imports, strip_js_comments, ImportRef};
use html_resolve::{
    find_case_insensitive, is_html_path, is_js_path, normalize_path, path_within, rel_of,
    resolve_module, resolve_ref,
};
use js_parser::{export_names_of_line, take_ident};

/// 单次扫描的文件数上限(声明文件 + 递归相对导入;防止异常工作区拖慢收尾)。
const MAX_SCAN_FILES: usize = 64;
/// 单文件读取上限(与占位符检查同口径)。
pub(super) const MAX_SCAN_BYTES: u64 = 512 * 1024;
/// 返回的问题条数上限(错误文案与前端展示都不宜无限长)。
const MAX_ISSUES: usize = 20;

pub(super) const JS_EXTENSIONS: &[&str] = &["js", "mjs", "cjs", "ts", "tsx", "jsx"];
pub(super) const TEXT_EXTENSIONS: &[&str] = &[
    "html", "htm", "js", "mjs", "cjs", "ts", "tsx", "jsx", "css", "json", "svg", "md", "txt", "xml",
];

/// 目标文本是否要求「单文件交付」(决定本地外部引用是否算失败)。
///
/// 只在**正向 cue** 出现且前文 8 个字符内没有否定词时成立;避免把
/// 「不要单文件」这类反向要求误判成单文件验收。cue 使用原文与 ASCII 小写双查,
/// 大小写不敏感(`Single-File`)。
pub(crate) fn single_file_requested(goal: &str) -> bool {
    let lower = goal.to_ascii_lowercase();
    let cues = [
        "单文件",
        "single-file",
        "single file",
        "唯一交付物",
        "一个 html 文件",
        "一个html文件",
        "只交付一个 html",
        "只交付一个html",
    ];
    for cue in cues {
        let mut search_from = 0;
        while let Some(pos) = lower[search_from..].find(cue) {
            let abs = search_from + pos;
            let prefix = &lower[..abs];
            let window: String = prefix
                .chars()
                .rev()
                .take(8)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            if !contains_negation(&window) {
                return true;
            }
            search_from = abs + cue.len();
        }
    }
    false
}

fn contains_negation(window: &str) -> bool {
    ["不要", "不用", "无需", "不是", "禁止", "避免", "非单文件"]
        .iter()
        .any(|w| window.contains(w))
}

/// 从文本里提取对外接口名(SKY-1;供上游摘要与静态接线检查共用)。
///
/// 支持本项目实际出现的形态:
/// - ES module:`export const/let/var/function/class/async function`(含逗号多声明)、
///   `export {a, b as c}`、`export default`、`export * from`(以 `*` 标记,名字比对跳过)、
///   `export type/interface/enum`;
/// - 经典脚本:`window.X =` / `global.X =`(历史产物 `window.MCWorldMain` 形态)。
///
/// 只取**名字**不取签名:签名仍要求总装主 fs_read 确认(参数顺序无法靠正则可靠提取);
/// 名字清单足以拦住「导入一个根本不存在的导出」这类实测硬错配。
/// 读失败/非文本返回空;结果去重排序并截断到 24 个(展示口径)。
pub(crate) fn extract_exports(text: &str) -> Vec<String> {
    let mut out = extract_exports_all(text);
    out.truncate(24);
    out
}

/// 完整导出名集合(静态接线检查用;不截断——大模块的合法导入不能因展示上限被误判)。
pub(crate) fn extract_exports_all(text: &str) -> Vec<String> {
    let cleaned = strip_js_comments(text);
    let mut out: Vec<String> = Vec::new();
    for raw in cleaned.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        for prefix in ["window.", "global."] {
            if let Some(rest) = line.strip_prefix(prefix) {
                let name = take_ident(rest);
                if !name.is_empty() {
                    out.push(name);
                }
                break;
            }
        }
        for name in export_names_of_line(line) {
            out.push(name);
        }
    }
    out.sort();
    out.dedup();
    out
}

/// 读文件并提取导出名;非 JS/TS、超限、读失败返回空。
pub(crate) fn file_exports(path: &Path) -> Vec<String> {
    let Some(text) = read_text(path) else {
        return Vec::new();
    };
    if !is_js_path(path) {
        return Vec::new();
    }
    extract_exports(&text)
}

/// 静态接线检查主入口。
///
/// `declared` 是 `TaskStep.files` 的声明路径(已归一化);扫描范围包含这些文件及
/// 它们通过相对 `import`/`<script src>`/`<link href>` 引用到的本地文件(最多
/// [MAX_SCAN_FILES] 个)。工作区不可访问时返回空(与交付摘要同口径,不制造假失败)。
pub(crate) fn wiring_issues(workspace: &Path, declared: &[String], goal: &str) -> Vec<String> {
    if !workspace.is_dir() {
        return Vec::new();
    }
    let single_file = single_file_requested(goal);
    let mut issues: Vec<String> = Vec::new();
    let mut scanned: HashSet<PathBuf> = HashSet::new();
    let mut queue: Vec<(String, PathBuf)> = Vec::new();
    // 全局命名检查要跨文件比对「生产者/消费者」,先攒文本再统一判定。
    // 上限 8MB:异常工作区不能把收尾内存打满(声明文件本身已限 512KB/个)。
    let mut texts: Vec<(String, String)> = Vec::new();
    let mut text_bytes = 0usize;
    for raw in declared {
        let Some(rel) = normalize_workspace_rel(raw) else {
            continue;
        };
        let abs = normalize_path(&workspace.join(&rel));
        if !path_within(workspace, &abs) || !abs.is_file() {
            continue;
        }
        queue.push((rel, abs));
    }
    while let Some((rel, abs)) = queue.pop() {
        if scanned.len() >= MAX_SCAN_FILES {
            break;
        }
        if !scanned.insert(abs.clone()) {
            continue;
        }
        let Some(text) = read_text(&abs) else {
            continue;
        };
        if text_bytes < 8 * 1024 * 1024 {
            text_bytes += text.len();
            texts.push((rel.clone(), text.clone()));
        }
        if is_html_path(&abs) {
            check_html(
                workspace,
                &rel,
                &abs,
                &text,
                single_file,
                &mut issues,
                &mut queue,
            );
        } else if is_js_path(&abs) {
            check_js(workspace, &rel, &abs, &text, &mut issues, &mut queue);
        }
    }
    issues.extend(global_wiring_issues(&texts));
    issues.sort();
    issues.dedup();
    issues.truncate(MAX_ISSUES);
    issues
}

/// 已知的 CDN/运行时全局:经典脚本模式下由外部 `<script src>` 提供,不在工作区声明,
/// 不能因为「没导出」就判失败。
const AMBIENT_GLOBALS: &[&str] = &[
    "THREE",
    "React",
    "ReactDOM",
    "Vue",
    "gsap",
    "TWEEN",
    "Matter",
    "p5",
    "d3",
    "Chart",
    "ace",
    "CodeMirror",
    "monaco",
    "anime",
    "lottie",
    "Howl",
    "Tone",
    "CANNON",
    "AMMO",
    "GUI",
    "dat",
    "Stats",
    "OrbitControls",
    "MapControls",
    "PointerLockControls",
    "TransformControls",
    "GLTFLoader",
    "FBXLoader",
    "OBJLoader",
    "MTLLoader",
    "RGBELoader",
    "DRACOLoader",
    "EffectComposer",
    "RenderPass",
    "ShaderPass",
    "UnrealBloomPass",
    "Sky",
    "Water",
];

/// 浏览器内置的 `window.*` 属性(读取它们不是应用全局)。
const BUILTIN_WINDOW_PROPS: &[&str] = &[
    "location",
    "navigator",
    "document",
    "console",
    "history",
    "screen",
    "performance",
    "crypto",
    "localStorage",
    "sessionStorage",
    "innerWidth",
    "innerHeight",
    "outerWidth",
    "outerHeight",
    "devicePixelRatio",
    "requestAnimationFrame",
    "cancelAnimationFrame",
    "setTimeout",
    "clearTimeout",
    "setInterval",
    "clearInterval",
    "addEventListener",
    "removeEventListener",
    "dispatchEvent",
    "matchMedia",
    "getComputedStyle",
    "alert",
    "confirm",
    "prompt",
    "open",
    "close",
    "focus",
    "blur",
    "scrollTo",
    "scrollBy",
    "fetch",
    "atob",
    "btoa",
    "URL",
    "Blob",
    "File",
    "FileReader",
    "Image",
    "Audio",
    "FormData",
    "XMLHttpRequest",
    "WebSocket",
    "Worker",
    "CustomEvent",
    "Event",
    "HTMLElement",
    "Element",
    "Node",
    "Promise",
    "Math",
    "JSON",
    "Date",
    "Object",
    "Array",
    "String",
    "Number",
    "Boolean",
    "RegExp",
    "Error",
    "Map",
    "Set",
    "WeakMap",
    "WeakSet",
    "Symbol",
    "Intl",
    "BigInt",
    "Reflect",
    "Proxy",
    "Uint8Array",
    "Float32Array",
    "ArrayBuffer",
    "DataView",
    "TextEncoder",
    "TextDecoder",
    "WebGLRenderingContext",
    "WebGL2RenderingContext",
    "ImageData",
    "Path2D",
    "OffscreenCanvas",
];

struct GlobalPatterns {
    producer: regex::Regex,
    producer_bracket: regex::Regex,
    require: regex::Regex,
    read: regex::Regex,
}

/// 惰性编译一次;编译失败(不应发生)返回 None,让调用方跳过而不 panic。
fn global_patterns() -> Option<&'static GlobalPatterns> {
    use std::sync::OnceLock;
    static RE: OnceLock<Option<GlobalPatterns>> = OnceLock::new();
    RE.get_or_init(|| {
        Some(GlobalPatterns {
            producer: regex::Regex::new(
                r"(?:window|global|globalThis)\s*\.\s*([A-Za-z_$][A-Za-z0-9_$]*)\s*=(=)?",
            )
            .ok()?,
            producer_bracket: regex::Regex::new(
                r#"(?:window|global|globalThis)\s*\[\s*["']([A-Za-z_$][A-Za-z0-9_$]*)["']\s*\]\s*=(=)?"#,
            )
            .ok()?,
            require: regex::Regex::new(
                r#"requireGlobal\s*\(\s*["']([A-Za-z_$][A-Za-z0-9_$]*)["']\s*\)"#,
            )
            .ok()?,
            read: regex::Regex::new(
                r"(?:window|global|globalThis)\s*\.\s*([A-Za-z_$][A-Za-z0-9_$]*)",
            )
            .ok()?,
        })
    })
    .as_ref()
}

/// 全局命名接线检查(SKY-1,2026-10-25)。
///
/// 空岛复跑暴露的形态:入口 `requireGlobal('BlockEngine')`,而上游只导出
/// `window.MC_BLOCK_ENGINE`;这类错配能静态判定,不该等审计自由文本或运行期空场景。
///
/// 判定只认高信号形态,避免把 CDN/内置全局误判:
/// - `requireGlobal('X')` 是模型自己写的查找助手,返回 null 即启动失败——X 未导出就报;
/// - `window.X` 读取在 X 未导出、但与某个已导出名字**规范化后相近**时报警(命名不一致);
/// - 注释里的示例、`window.THREE` 等外部全局、浏览器内置属性不算。
///
/// 返回项带文件相对路径,进 `delivery.content_issues` 后由终态门槛降 partial。
pub(crate) fn global_wiring_issues(texts: &[(String, String)]) -> Vec<String> {
    let Some(pat) = global_patterns() else {
        return Vec::new();
    };
    let mut produced: HashSet<String> = HashSet::new();
    let mut cleaned: Vec<(&str, String)> = Vec::new();
    for (rel, text) in texts {
        let lower = rel.to_ascii_lowercase();
        if lower.ends_with(".html") || lower.ends_with(".htm") {
            let html = strip_html_comments(text);
            for body in html_inline_scripts(&html) {
                cleaned.push((rel.as_str(), strip_js_comments(&body)));
            }
        } else if is_js_rel(rel) {
            cleaned.push((rel.as_str(), strip_js_comments(text)));
        }
    }
    for (_, text) in &cleaned {
        for caps in pat.producer.captures_iter(text) {
            if caps.get(2).is_some() {
                continue; // `==` 比较,不是赋值
            }
            produced.insert(caps[1].to_string());
        }
        for caps in pat.producer_bracket.captures_iter(text) {
            if caps.get(2).is_some() {
                continue;
            }
            produced.insert(caps[1].to_string());
        }
    }
    let ambient =
        |name: &str| AMBIENT_GLOBALS.contains(&name) || BUILTIN_WINDOW_PROPS.contains(&name);
    let mut issues: Vec<String> = Vec::new();
    for (rel, text) in &cleaned {
        for caps in pat.require.captures_iter(text) {
            let name = &caps[1];
            if produced.contains(name) || ambient(name) {
                continue;
            }
            if let Some(near) = produced
                .iter()
                .filter(|p| fuzzy_global_match(name, p))
                .min_by_key(|p| p.len())
            {
                issues.push(format!(
                    "{rel}:requireGlobal('{name}') 找不到全局对象;工作区导出的相近名称是 {near}(全局命名不一致)"
                ));
            } else {
                issues.push(format!(
                    "{rel}:requireGlobal('{name}') 找不到全局对象(工作区未导出该全局)"
                ));
            }
        }
        for caps in pat.read.captures_iter(text) {
            let whole = caps.get(0).map(|m| m.end()).unwrap_or(text.len());
            let after = text[whole..].trim_start();
            if after.starts_with('=') {
                continue; // 赋值/比较,不是读取
            }
            let name = &caps[1];
            if produced.contains(name) || ambient(name) {
                continue;
            }
            if let Some(near) = produced
                .iter()
                .filter(|p| fuzzy_global_match(name, p))
                .min_by_key(|p| p.len())
            {
                issues.push(format!(
                    "{rel}:读取 window.{name},但工作区只导出了 {near}(全局命名不一致)"
                ));
            }
        }
    }
    issues.sort();
    issues.dedup();
    issues.truncate(MAX_ISSUES);
    issues
}

fn is_js_rel(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    JS_EXTENSIONS
        .iter()
        .any(|ext| lower.ends_with(&format!(".{ext}")))
}

/// 规范化全局名:只保留 ASCII 字母数字并小写;导出名允许去掉 `MC` 前缀。
/// 包含匹配只在两侧都不短于 6 个字符时启用,避免 `UI`/`GameUI` 这类噪声;
/// 去前缀后的**完全相等**不受长度限制(`MC_APP` 与 `App` 是典型的命名不一致)。
fn fuzzy_global_match(consumer: &str, produced: &str) -> bool {
    let c: String = consumer
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    let p: String = produced
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    if c == p {
        return true;
    }
    if let Some(stripped) = p.strip_prefix("mc") {
        if stripped == c {
            return true;
        }
    }
    c.len() >= 6 && p.len() >= 6 && (p.contains(&c) || c.contains(&p))
}

/// 提取 HTML 里所有**内联** `<script>` 正文(带 `src` 的外链脚本不算)。
fn html_inline_scripts(text: &str) -> Vec<String> {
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
        let Some(close) = find_case_insensitive(&lower, tag_end + 1, "</script>") else {
            break;
        };
        let has_src = attr_value(attrs, "src").is_some();
        if !has_src {
            out.push(text[tag_end + 1..close].to_string());
        }
        pos = close + "</script>".len();
    }
    out
}

/// 对**尚未落盘**的单文件 HTML 文本做自包含检查(SKY-8,2026-10-24)。
///
/// 与 [`wiring_issues`] 的单文件分支同口径:HTML 不得引用工作区本地资源
/// (`script[src]`/`link[href]`/`img[src]`/`source[src]`),内联 module 不得相对
/// `import` 本地模块;CDN / `data:` / `blob:` / `#` 放行。`fs_inline_html` 在写入口
/// 之前调用本函数——校验失败不落盘,避免把非自包含半成品交给交付门槛。
///
/// 只做文本判定,不解析完整 HTML/JS 语法;返回项形如
/// `index.html:单文件交付不得引用本地外部资源 ./parts/a.js`。
pub(crate) fn single_file_text_issues(rel: &str, html: &str) -> Vec<String> {
    let cleaned = strip_html_comments(html);
    let mut issues: Vec<String> = Vec::new();
    for block in html_inline_modules(&cleaned) {
        for import in parse_imports(&block) {
            if is_relative_spec(&import.specifier) {
                issues.push(format!(
                    "{rel}:单文件交付不得在脚本内导入本地模块 {}",
                    import.specifier
                ));
            }
        }
    }
    for reference in html_local_refs(&cleaned) {
        issues.push(format!("{rel}:单文件交付不得引用本地外部资源 {reference}"));
    }
    issues.extend(global_wiring_issues(&[(rel.to_string(), html.to_string())]));
    issues.sort();
    issues.dedup();
    issues.truncate(MAX_ISSUES);
    issues
}

fn check_js(
    workspace: &Path,
    rel: &str,
    abs: &Path,
    text: &str,
    issues: &mut Vec<String>,
    queue: &mut Vec<(String, PathBuf)>,
) {
    for import in parse_imports(text) {
        if !is_relative_spec(&import.specifier) {
            continue;
        }
        let Some(target) = resolve_module(workspace, abs, &import.specifier) else {
            issues.push(format!("{rel}:引用了不存在的模块 {}", import.specifier));
            continue;
        };
        if is_js_path(&target) {
            queue.push((rel_of(workspace, &target), target.clone()));
        }
        check_imported_names(rel, &import, &target, issues);
    }
}

fn check_html(
    workspace: &Path,
    rel: &str,
    abs: &Path,
    text: &str,
    single_file: bool,
    issues: &mut Vec<String>,
    queue: &mut Vec<(String, PathBuf)>,
) {
    let cleaned = strip_html_comments(text);
    for block in html_inline_modules(&cleaned) {
        for import in parse_imports(&block) {
            if !is_relative_spec(&import.specifier) {
                continue;
            }
            if single_file {
                issues.push(format!(
                    "{rel}:单文件交付不得在脚本内导入本地模块 {}",
                    import.specifier
                ));
                continue;
            }
            let Some(target) = resolve_module(workspace, abs, &import.specifier) else {
                issues.push(format!(
                    "{rel}:内联脚本引用了不存在的模块 {}",
                    import.specifier
                ));
                continue;
            };
            if is_js_path(&target) {
                queue.push((rel_of(workspace, &target), target.clone()));
            }
            check_imported_names(rel, &import, &target, issues);
        }
    }
    for reference in html_local_refs(&cleaned) {
        if single_file {
            issues.push(format!("{rel}:单文件交付不得引用本地外部资源 {reference}"));
            continue;
        }
        let Some(target) = resolve_ref(workspace, abs, &reference) else {
            issues.push(format!("{rel}:引用的本地资源 {reference} 不存在"));
            continue;
        };
        if is_js_path(&target) {
            queue.push((rel_of(workspace, &target), target.clone()));
        }
    }
}

fn check_imported_names(rel: &str, import: &ImportRef, target: &Path, issues: &mut Vec<String>) {
    if import.type_only || target.extension().is_none() {
        return;
    }
    if !is_js_path(target) {
        return;
    }
    if import.named.is_empty() && !import.has_default {
        return;
    }
    let Some(text) = read_text(target) else {
        return;
    };
    let exports = extract_exports_all(&text);
    // 识别不了的导出形态(CommonJS / 动态导出):宁可跳过,不制造假失败。
    if exports.is_empty() || exports.iter().any(|e| e == "*") {
        return;
    }
    if import.has_default && !exports.iter().any(|e| e == "default") {
        issues.push(format!(
            "{rel}:从 {} 导入 default,但目标文件没有 default 导出",
            import.specifier
        ));
    }
    for name in &import.named {
        if !exports.iter().any(|e| e == name) {
            issues.push(format!(
                "{rel}:从 {} 导入的 {name} 未被目标文件导出",
                import.specifier
            ));
        }
    }
}

