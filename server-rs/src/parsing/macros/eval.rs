// ST 兼容宏求值引擎:四层流水线、嵌套先解、scoped 两步 trim+dedent、后处理。
use super::builtins::{invoke_builtin, is_readonly_allowed, lookup_spec, ELSE_MARKER, TRIM_MARKER};
use super::cond::eval_if_macro;
use super::vars::{eval_shorthand, EvalState};
use super::{MacroCtx, MacroExt};

const MAX_RECURSION_DEPTH: u8 = 32;

/// 四层流水线入口:预处理 → 源码序递归解析/求值 → 后处理。
pub(super) fn run_pipeline(
    text: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &MacroExt<'_>,
    readonly: bool,
) -> String {
    let preprocessed = preprocess_legacy_tags(text);
    let mut state = EvalState::default();
    let evaluated = eval_slice_depth_inner(
        &preprocessed,
        0,
        &preprocessed,
        ctx,
        ext,
        &mut state,
        readonly,
        0,
        None,
    );
    postprocess(&evaluated, true)
}

/// 专用于正则 `findRegex` 的只读宏求值流水线:
/// - 仅对顶层成功求值的宏输出应用可选 `regex::escape`,绝不破坏外围正则语法或内层嵌套参数;
/// - 后处理保留 `\{` / `\}` 反斜杠(保护正则字面花括号与 `regex::escape` 产物)。
pub(super) fn run_pipeline_for_regex(
    pattern: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &MacroExt<'_>,
    escape_values: bool,
) -> String {
    let preprocessed = preprocess_legacy_tags(pattern);
    let mut state = EvalState::default();
    let esc: &dyn Fn(&str) -> String = &regex::escape;
    let transform = if escape_values { Some(esc) } else { None };
    let evaluated = eval_slice_depth_inner(
        &preprocessed,
        0,
        &preprocessed,
        ctx,
        ext,
        &mut state,
        true,
        0,
        transform,
    );
    postprocess(&evaluated, false)
}

/// 第 1 层:预处理(兼容旧式 <USER> / <BOT> 写法;精准大写避免碰撞小写 HTML/XML 标签)。
pub(super) fn preprocess_legacy_tags(text: &str) -> String {
    if !text.contains("<USER>") && !text.contains("<BOT>") {
        return text.to_string();
    }
    text.replace("<USER>", "{{user}}")
        .replace("<BOT>", "{{char}}")
}

/// 第 4 层:后处理(清理残留 else 标记 → 处理 trim 标记及两侧换行 → 按需还原转义花括号)。
fn postprocess(text: &str, unescape_braces_flag: bool) -> String {
    let mut s = if text.contains(ELSE_MARKER) {
        text.replace(ELSE_MARKER, "")
    } else {
        text.to_string()
    };
    if s.contains(TRIM_MARKER) {
        s = apply_trim_markers(&s);
    }
    if unescape_braces_flag && (s.contains("\\{") || s.contains("\\}")) {
        s = unescape_braces(&s);
    }
    s
}

/// 删除所有 TRIM_MARKER 及其左右紧邻的换行符(\r / \n)。
fn apply_trim_markers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(pos) = rest.find(TRIM_MARKER) {
        let before = &rest[..pos];
        // 剥离 marker 左侧紧邻的所有 \r / \n
        let trimmed_before = before.trim_end_matches(['\r', '\n']);
        out.push_str(trimmed_before);
        let after = &rest[pos + TRIM_MARKER.len()..];
        // 剥离 marker 右侧紧邻的所有 \r / \n
        rest = after.trim_start_matches(['\r', '\n']);
    }
    out.push_str(rest);
    out
}

fn unescape_braces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(&next) = chars.peek() {
                if next == '{' || next == '}' {
                    out.push(next);
                    chars.next();
                    continue;
                }
            }
        }
        out.push(c);
    }
    out
}

/// 对外暴露给 vars.rs 的递归求值入口(带偏移传递)
pub(super) fn eval_slice(
    slice: &str,
    base_offset: usize,
    source_full: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &MacroExt<'_>,
    state: &mut EvalState,
    readonly: bool,
) -> String {
    eval_slice_depth(
        slice,
        base_offset,
        source_full,
        ctx,
        ext,
        state,
        readonly,
        1,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_slice_depth(
    text: &str,
    base_offset: usize,
    source_full: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &MacroExt<'_>,
    state: &mut EvalState,
    readonly: bool,
    depth: u8,
) -> String {
    eval_slice_depth_inner(
        text,
        base_offset,
        source_full,
        ctx,
        ext,
        state,
        readonly,
        depth,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn eval_slice_depth_inner(
    text: &str,
    base_offset: usize,
    source_full: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &MacroExt<'_>,
    state: &mut EvalState,
    readonly: bool,
    depth: u8,
    top_level_transform: Option<&dyn Fn(&str) -> String>,
) -> String {
    if depth >= MAX_RECURSION_DEPTH || !text.contains("{{") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        // 反斜杠转义花括号:原样保留到后处理阶段再还原
        if bytes[i] == b'\\'
            && i + 1 < bytes.len()
            && (bytes[i + 1] == b'{' || bytes[i + 1] == b'}')
        {
            out.push('\\');
            out.push(bytes[i + 1] as char);
            i += 2;
            continue;
        }

        // 三连及以上花括号 {{{char}}}:先输出前导字面 '{',再把剩余部分当宏解析
        if bytes[i] == b'{' && i + 2 < bytes.len() && bytes[i + 1] == b'{' && bytes[i + 2] == b'{' {
            out.push('{');
            i += 1;
            continue;
        }

        if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            if let Some(end) = find_balanced_macro_end(text, i + 2) {
                let inner = &text[i + 2..end];
                let macro_offset = base_offset + i;

                // 1) {{//}}...{{///}} 块级注释宏与 {{//...}} 行内注释宏:
                // 整行仅空白+注释时吸收行尾换行,行内仅删自身(块级注释整体删除不泄漏正文或 {{///}})
                if inner.trim_start().starts_with("//") {
                    let close_end = if inner.trim() == "//" {
                        find_matching_comment_close(text, end + 2).unwrap_or(end + 2)
                    } else {
                        end + 2
                    };
                    let line_prefix_blank = out
                        .rsplit_once('\n')
                        .map(|(_, tail)| tail)
                        .unwrap_or(&out)
                        .chars()
                        .all(|c| c == ' ' || c == '\t');
                    let mut j = close_end;
                    while j < bytes.len()
                        && (bytes[j] == b' ' || bytes[j] == b'\t' || bytes[j] == b'\r')
                    {
                        j += 1;
                    }
                    if line_prefix_blank && j < bytes.len() && bytes[j] == b'\n' {
                        let keep_len = out.rfind('\n').map(|p| p + 1).unwrap_or(0);
                        out.truncate(keep_len);
                        i = j + 1;
                    } else {
                        i = close_end;
                    }
                    continue;
                }

                // 2) 变量简写语法 {{.name...}} / {{$name...}}
                if let Some((res, evaluated)) = eval_shorthand(
                    inner,
                    macro_offset + 2,
                    source_full,
                    ctx,
                    ext,
                    state,
                    readonly,
                ) {
                    if depth == 0 && evaluated {
                        if let Some(tf) = top_level_transform {
                            out.push_str(&tf(&res));
                        } else {
                            out.push_str(&res);
                        }
                    } else {
                        out.push_str(&res);
                    }
                    i = end + 2;
                    continue;
                }

                // 3) 常规/块级/条件宏解析与求值(提取当前行前导缩进供 format_*_variable_quoted 保齐)
                let cur_line = out.rsplit_once('\n').map(|(_, tail)| tail).unwrap_or(&out);
                let indent_len = cur_line
                    .bytes()
                    .take_while(|&b| b == b' ' || b == b'\t')
                    .count();
                let line_indent = cur_line[..indent_len].to_string();
                let (rendered, next_pos, evaluated) = eval_macro_tag(
                    text,
                    i,
                    end,
                    base_offset,
                    source_full,
                    &line_indent,
                    ctx,
                    ext,
                    state,
                    readonly,
                    depth,
                );
                if depth == 0 && evaluated {
                    if let Some(tf) = top_level_transform {
                        out.push_str(&tf(&rendered));
                    } else {
                        out.push_str(&rendered);
                    }
                } else {
                    out.push_str(&rendered);
                }
                i = next_pos;
                continue;
            }
        }

        // 普通 UTF-8 字符按整体推进
        let ch = text[i..].chars().next().expect("i 在界内");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// 查找与 `from`(紧跟开 `{{` 之后)配对的闭 `}}` 字节位置(支持嵌套 `{{...}}` 与 `\{`/`\}` 转义)。
pub(super) fn find_balanced_macro_end(text: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = from;
    let mut depth = 1usize;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 1 < bytes.len()
            && (bytes[i + 1] == b'{' || bytes[i + 1] == b'}')
        {
            i += 2;
            continue;
        }
        if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            // 处理内部 {{{char}}} 的前导字面 '{'
            if i + 2 < bytes.len() && bytes[i + 2] == b'{' {
                i += 1;
                continue;
            }
            depth += 1;
            i += 2;
            continue;
        }
        if bytes[i] == b'}' && i + 1 < bytes.len() && bytes[i + 1] == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
            i += 2;
            continue;
        }
        i += 1;
    }
    None
}

/// 寻找与块注释 `{{//}}` 配对的闭标签 `{{///}}`(支持嵌套 `{{//}}...{{///}}`),返回闭标签后的字节位置。
fn find_matching_comment_close(text: &str, from: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut i = from;
    let mut depth = 1usize;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 1 < bytes.len()
            && (bytes[i + 1] == b'{' || bytes[i + 1] == b'}')
        {
            i += 2;
            continue;
        }
        if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            if i + 2 < bytes.len() && bytes[i + 2] == b'{' {
                i += 1;
                continue;
            }
            if let Some(end) = find_balanced_macro_end(text, i + 2) {
                let inner_trim = text[i + 2..end].trim();
                if inner_trim == "///" {
                    depth -= 1;
                    if depth == 0 {
                        return Some(end + 2);
                    }
                } else if inner_trim == "//" {
                    depth += 1;
                }
                i = end + 2;
                continue;
            }
        }
        i += 1;
    }
    None
}

/// 宏参数分隔形态(供 {{random::1,10}} vs {{random:1,10}} 区分候选列表与数值范围)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ArgSep {
    None,
    DoubleColon,
    SingleColon,
    Space,
}

/// 解析单个标签内文:提取标志位、宏名与原始参数(带相对偏移)。
pub(super) struct ParsedTag<'a> {
    pub(super) preserve_whitespace: bool,
    pub(super) is_closing: bool,
    pub(super) name_lower: String,
    pub(super) arg_sep: ArgSep,
    pub(super) raw_args: Vec<(&'a str, usize)>,
}

pub(super) fn parse_tag<'a>(inner: &'a str, inner_offset: usize) -> Option<ParsedTag<'a>> {
    let trimmed_start = inner.trim_start();
    let lead_ws = inner.len() - trimmed_start.len();
    let mut s = trimmed_start;
    let mut cursor = inner_offset + lead_ws;

    let mut preserve_whitespace = false;
    let mut is_closing = false;

    // 剥离前导标志位(! ? ~ # /)
    while let Some(first) = s.chars().next() {
        match first {
            '#' => {
                preserve_whitespace = true;
                s = &s[1..];
                cursor += 1;
            }
            '/' => {
                is_closing = true;
                s = &s[1..];
                cursor += 1;
            }
            '!' | '?' | '~' => {
                s = &s[1..];
                cursor += 1;
            }
            _ => break,
        }
    }

    let after_flags = s.trim_start();
    cursor += s.len() - after_flags.len();
    s = after_flags;

    // 读取宏名标识符(ASCII 字母/下划线开头,后续字母/数字/下划线/连字符)
    let mut name_len = 0usize;
    for (idx, ch) in s.char_indices() {
        let ok = if idx == 0 {
            ch.is_ascii_alphabetic() || ch == '_'
        } else {
            ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || ch == '+'
        };
        // '+' 仅在 time_UTC+8 场景允许
        if ok && (ch != '+' || s[..idx].to_ascii_lowercase().starts_with("time_utc")) {
            name_len = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if name_len == 0 {
        return None;
    }
    let name_lower = s[..name_len].to_ascii_lowercase();
    let rest = &s[name_len..];
    let rest_offset = cursor + name_len;

    if is_closing {
        if rest.trim().is_empty() {
            return Some(ParsedTag {
                preserve_whitespace,
                is_closing: true,
                name_lower,
                arg_sep: ArgSep::None,
                raw_args: Vec::new(),
            });
        }
        return None;
    }

    // 三种参数分隔形态:无参 / :: 多参 / : 单参 / 空白单参
    if rest.trim().is_empty() {
        return Some(ParsedTag {
            preserve_whitespace,
            is_closing: false,
            name_lower,
            arg_sep: ArgSep::None,
            raw_args: Vec::new(),
        });
    }

    // 允许宏名与 :: 之间有空白({{ 名 :: 参数 }})
    let rest_trimmed_left = rest.trim_start();
    let ws_before_sep = rest.len() - rest_trimmed_left.len();

    if let Some(after_dc) = rest_trimmed_left.strip_prefix("::") {
        let args_base = rest_offset + ws_before_sep + 2;
        let raw_args = split_top_level_double_colon(after_dc, args_base);
        return Some(ParsedTag {
            preserve_whitespace,
            is_closing: false,
            name_lower,
            arg_sep: ArgSep::DoubleColon,
            raw_args,
        });
    }

    if let Some(after_sc) = rest_trimmed_left.strip_prefix(':') {
        // 单冒号 legacy:整段为一个参数,不按 :: 切分
        let arg_base = rest_offset + ws_before_sep + 1;
        let (arg, off) = trim_arg_slice(after_sc, arg_base);
        return Some(ParsedTag {
            preserve_whitespace,
            is_closing: false,
            name_lower,
            arg_sep: ArgSep::SingleColon,
            raw_args: vec![(arg, off)],
        });
    }

    if ws_before_sep > 0 {
        // 空格分隔单参:整段为一个参数,不按 :: 切分
        let arg_base = rest_offset + ws_before_sep;
        let (arg, off) = trim_arg_slice(rest_trimmed_left, arg_base);
        return Some(ParsedTag {
            preserve_whitespace,
            is_closing: false,
            name_lower,
            arg_sep: ArgSep::Space,
            raw_args: vec![(arg, off)],
        });
    }

    None
}

fn trim_arg_slice(s: &str, base: usize) -> (&str, usize) {
    let trimmed_start = s.trim_start();
    let lead = s.len() - trimmed_start.len();
    (trimmed_start.trim_end(), base + lead)
}

/// 按顶层 `::` 切分参数(忽略嵌套 `{{...}}` 内部的 `::`),并对每段做词法级首尾空白剥离。
fn split_top_level_double_colon(s: &str, base: usize) -> Vec<(&str, usize)> {
    let mut parts = Vec::new();
    let bytes = s.as_bytes();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 1 < bytes.len()
            && (bytes[i + 1] == b'{' || bytes[i + 1] == b'}')
        {
            i += 2;
            continue;
        }
        if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            if i + 2 < bytes.len() && bytes[i + 2] == b'{' {
                i += 1;
                continue;
            }
            depth += 1;
            i += 2;
            continue;
        }
        if bytes[i] == b'}' && i + 1 < bytes.len() && bytes[i + 1] == b'}' {
            depth = depth.saturating_sub(1);
            i += 2;
            continue;
        }
        if depth == 0 && bytes[i] == b':' && i + 1 < bytes.len() && bytes[i + 1] == b':' {
            parts.push(trim_arg_slice(&s[start..i], base + start));
            i += 2;
            start = i;
            continue;
        }
        i += 1;
    }
    parts.push(trim_arg_slice(&s[start..], base + start));
    parts
}

/// 寻找与 `open_name` 配对的 `{{/open_name}}` 闭标签位置,返回 `(body_end, close_tag_after)`。
pub(super) fn find_matching_close_tag(
    text: &str,
    from: usize,
    open_name: &str,
) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut i = from;
    let mut depth = 1usize;

    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 1 < bytes.len()
            && (bytes[i + 1] == b'{' || bytes[i + 1] == b'}')
        {
            i += 2;
            continue;
        }
        if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            if i + 2 < bytes.len() && bytes[i + 2] == b'{' {
                i += 1;
                continue;
            }
            if let Some(end) = find_balanced_macro_end(text, i + 2) {
                let inner = &text[i + 2..end];
                if let Some(tag) = parse_tag(inner, 0) {
                    if tag.name_lower == open_name {
                        if tag.is_closing {
                            depth -= 1;
                            if depth == 0 {
                                return Some((i, end + 2));
                            }
                        } else if open_name != "if" || tag.raw_args.len() <= 1 {
                            depth += 1;
                        }
                    }
                }
                i = end + 2;
                continue;
            }
        }
        i += 1;
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn eval_macro_tag(
    text: &str,
    open_pos: usize,
    close_pos: usize,
    base_offset: usize,
    source_full: &str,
    line_indent: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &MacroExt<'_>,
    state: &mut EvalState,
    readonly: bool,
    depth: u8,
) -> (String, usize, bool) {
    let raw_whole = &text[open_pos..close_pos + 2];
    let inner = &text[open_pos + 2..close_pos];
    let inner_offset = base_offset + open_pos + 2;

    let Some(tag) = parse_tag(inner, inner_offset) else {
        // 无法识别的标签:未知宏保留外壳,内部嵌套宏求值(只读态直接保留)
        return (
            preserve_unknown(
                inner,
                inner_offset,
                source_full,
                ctx,
                ext,
                state,
                readonly,
                depth,
            ),
            close_pos + 2,
            false,
        );
    };

    // 未配对的闭标签 {{/name}}:原样保留
    if tag.is_closing {
        return (raw_whole.to_string(), close_pos + 2, false);
    }

    let Some(spec) = lookup_spec(&tag.name_lower) else {
        return (
            preserve_unknown(
                inner,
                inner_offset,
                source_full,
                ctx,
                ext,
                state,
                readonly,
                depth,
            ),
            close_pos + 2,
            false,
        );
    };

    // 只读模式下禁止执行变更宏/非确定性宏:原样保留
    if readonly && !is_readonly_allowed(&tag.name_lower) {
        return (raw_whole.to_string(), close_pos + 2, false);
    }

    // 延迟参数解析分支:{{if}}
    if spec.is_delayed && tag.name_lower == "if" {
        let (out, next_pos) = eval_if_macro(
            text,
            &tag,
            open_pos,
            close_pos,
            base_offset,
            source_full,
            ctx,
            ext,
            state,
            readonly,
            depth,
        );
        let unclosed_or_empty = tag.raw_args.is_empty()
            || (tag.raw_args.len() == 1 && next_pos == close_pos + 2 && out == raw_whole);
        return (out, next_pos, !unclosed_or_empty);
    }

    // 尝试匹配 scoped 闭标签(仅当宏允许额外参数且非列表宏)
    let mut scoped_body: Option<(&str, usize, usize)> = None;
    if spec.accepts_scoped(tag.raw_args.len()) {
        if let Some((body_end, after_close)) =
            find_matching_close_tag(text, close_pos + 2, &tag.name_lower)
        {
            scoped_body = Some((
                &text[close_pos + 2..body_end],
                base_offset + close_pos + 2,
                after_close,
            ));
        }
    }

    // 内层先解:按源码顺序逐个求值显式参数
    let mut eval_args: Vec<String> = Vec::with_capacity(tag.raw_args.len() + 1);
    for &(arg_raw, arg_off) in &tag.raw_args {
        eval_args.push(eval_slice_depth(
            arg_raw,
            arg_off,
            source_full,
            ctx,
            ext,
            state,
            readonly,
            depth + 1,
        ));
    }

    let next_pos = if let Some((body_raw, body_off, after_close)) = scoped_body {
        let body_eval = eval_slice_depth(
            body_raw,
            body_off,
            source_full,
            ctx,
            ext,
            state,
            readonly,
            depth + 1,
        );
        let trimmed = trim_scoped_content(&body_eval, tag.preserve_whitespace);
        eval_args.push(trimmed);
        after_close
    } else {
        close_pos + 2
    };

    match invoke_builtin(
        &tag.name_lower,
        &eval_args,
        tag.arg_sep,
        base_offset + open_pos,
        source_full,
        line_indent,
        ctx,
        ext,
        state,
    ) {
        Ok(out) => (out, next_pos, true),
        // strictArgs 不符 → 原样保留整段源文本
        Err(()) => (text[open_pos..next_pos].to_string(), next_pos, false),
    }
}

#[allow(clippy::too_many_arguments)]
fn preserve_unknown(
    inner: &str,
    inner_offset: usize,
    source_full: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &MacroExt<'_>,
    state: &mut EvalState,
    readonly: bool,
    depth: u8,
) -> String {
    if inner.contains("{{") {
        let resolved_inner = eval_slice_depth(
            inner,
            inner_offset,
            source_full,
            ctx,
            ext,
            state,
            readonly,
            depth + 1,
        );
        format!("{{{{{resolved_inner}}}}}")
    } else {
        format!("{{{{{}}}}}", inner.trim())
    }
}

// ===================== ST 两步 scoped 修剪(trim + dedent) =====================

/// ST 契约(macro.trim.semantics):
/// - `preserve_whitespace == true`(`#` 标志)→ 原样返回(不 trim 不 dedent)
/// - 以第一个非空行的前导空白长度为基准 `base`:
///   - `base == 0` → 退化为整体 `.trim()`
///   - 否则每行前导 ≥ base 切掉前 base 字节;更浅的行仅 `trim_start`;最后整体 `.trim()`
pub(super) fn trim_scoped_content(content: &str, preserve_whitespace: bool) -> String {
    if content.is_empty() || preserve_whitespace {
        return content.to_string();
    }
    let lines: Vec<&str> = content.split('\n').collect();
    let base = lines
        .iter()
        .find(|line| !line.trim().is_empty())
        .map(|line| leading_ws_chars(line))
        .unwrap_or(0);
    if base == 0 {
        return content.trim().to_string();
    }
    let dedented: Vec<String> = lines
        .into_iter()
        .map(|line| {
            let ws = leading_ws_chars(line);
            if ws >= base {
                line.chars().skip(base).collect()
            } else {
                line.trim_start().to_string()
            }
        })
        .collect();
    dedented.join("\n").trim().to_string()
}

fn leading_ws_chars(line: &str) -> usize {
    line.chars().take_while(|c| *c == ' ' || *c == '\t').count()
}
