// 延迟求值条件宏 {{if}}...{{else}}...{{/if}} 与顶层条件表达式解析。
use super::builtins::{invoke_builtin, is_readonly_allowed, lookup_spec};
use super::eval::{
    eval_slice_depth, find_balanced_macro_end, find_matching_close_tag, parse_tag,
    trim_scoped_content, ParsedTag,
};
use super::vars::{
    get_global_raw, get_local_raw, is_falsy, parse_st_number, strip_matching_quotes, EvalState,
};
use super::{MacroCtx, MacroExt};

#[allow(clippy::too_many_arguments)]
pub(super) fn eval_if_macro(
    text: &str,
    tag: &ParsedTag<'_>,
    open_pos: usize,
    close_pos: usize,
    base_offset: usize,
    source_full: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &MacroExt<'_>,
    state: &mut EvalState,
    readonly: bool,
    depth: u8,
) -> (String, usize) {
    if tag.raw_args.is_empty() {
        return (text[open_pos..close_pos + 2].to_string(), close_pos + 2);
    }

    let (cond_raw, cond_off) = tag.raw_args[0];

    // 形态 1:块式 {{if cond}}...{{else}}...{{/if}}
    if tag.raw_args.len() == 1 {
        let Some((body_end, after_close)) = find_matching_close_tag(text, close_pos + 2, "if")
        else {
            // 未闭合的 {{if cond}} → 原样保留
            return (text[open_pos..close_pos + 2].to_string(), close_pos + 2);
        };
        let body = &text[close_pos + 2..body_end];
        let body_base = base_offset + close_pos + 2;
        let (then_raw, then_off, else_opt) = split_top_level_else(body, body_base);

        let cond_truth = eval_condition(
            cond_raw,
            cond_off,
            source_full,
            ctx,
            ext,
            state,
            readonly,
            depth + 1,
        );
        let chosen = if cond_truth {
            Some((then_raw, then_off))
        } else {
            else_opt
        };
        let out = match chosen {
            Some((branch_raw, branch_off)) => {
                let evaled = eval_slice_depth(
                    branch_raw,
                    branch_off,
                    source_full,
                    ctx,
                    ext,
                    state,
                    readonly,
                    depth + 1,
                );
                trim_scoped_content(&evaled, tag.preserve_whitespace)
            }
            None => String::new(),
        };
        return (out, after_close);
    }

    // 形态 2:内联式 {{if::cond::then}} 或 {{if::cond::then::else}}
    let cond_truth = eval_condition(
        cond_raw,
        cond_off,
        source_full,
        ctx,
        ext,
        state,
        readonly,
        depth + 1,
    );
    let chosen = if cond_truth {
        Some(tag.raw_args[1])
    } else {
        tag.raw_args.get(2).copied()
    };
    let out = match chosen {
        Some((branch_raw, branch_off)) => eval_slice_depth(
            branch_raw,
            branch_off,
            source_full,
            ctx,
            ext,
            state,
            readonly,
            depth + 1,
        ),
        None => String::new(),
    };
    (out, close_pos + 2)
}

/// 仅在顶层寻找 `{{else}}` 切分真假分支(嵌套 `{{if}}...{{else}}...{{/if}}` 不会被误切)。
fn split_top_level_else(body: &str, body_base: usize) -> (&str, usize, Option<(&str, usize)>) {
    let bytes = body.as_bytes();
    let mut i = 0usize;
    let mut if_depth = 0usize;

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
            if let Some(end) = find_balanced_macro_end(body, i + 2) {
                let inner = &body[i + 2..end];
                if let Some(tag) = parse_tag(inner, 0) {
                    if tag.name_lower == "if" {
                        if tag.is_closing {
                            if_depth = if_depth.saturating_sub(1);
                        } else if tag.raw_args.len() <= 1 {
                            if_depth += 1;
                        }
                    } else if tag.name_lower == "else"
                        && !tag.is_closing
                        && tag.raw_args.is_empty()
                        && if_depth == 0
                    {
                        return (
                            &body[..i],
                            body_base,
                            Some((&body[end + 2..], body_base + end + 2)),
                        );
                    }
                }
                i = end + 2;
                continue;
            }
        }
        i += 1;
    }
    (body, body_base, None)
}

/// 条件表达式求值:支持 `||` / `&&`、比较符(`==` `!=` `>=` `<=` `>` `<`)、`!` 取反、
/// 变量简写(`.x`/`$x`)、裸零参宏名(`personality`)、嵌套宏与字面文本。
#[allow(clippy::too_many_arguments)]
fn eval_condition(
    raw: &str,
    offset: usize,
    source_full: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &MacroExt<'_>,
    state: &mut EvalState,
    readonly: bool,
    depth: u8,
) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return false;
    }
    if let Some((lhs, rhs, rhs_off)) = split_top_level_op(trimmed, offset, "||") {
        return eval_condition(lhs, offset, source_full, ctx, ext, state, readonly, depth)
            || eval_condition(rhs, rhs_off, source_full, ctx, ext, state, readonly, depth);
    }
    if let Some((lhs, rhs, rhs_off)) = split_top_level_op(trimmed, offset, "&&") {
        return eval_condition(lhs, offset, source_full, ctx, ext, state, readonly, depth)
            && eval_condition(rhs, rhs_off, source_full, ctx, ext, state, readonly, depth);
    }
    for op in ["==", "!=", ">=", "<=", ">", "<"] {
        if let Some((lhs, rhs, rhs_off)) = split_top_level_op(trimmed, offset, op) {
            let lval =
                resolve_cond_atom(lhs, offset, source_full, ctx, ext, state, readonly, depth);
            let rval =
                resolve_cond_atom(rhs, rhs_off, source_full, ctx, ext, state, readonly, depth);
            let lclean = strip_matching_quotes(&lval);
            let rclean = strip_matching_quotes(&rval);
            return match op {
                "==" => lclean.trim() == rclean.trim(),
                "!=" => lclean.trim() != rclean.trim(),
                ">" | ">=" | "<" | "<=" => {
                    match (parse_st_number(&lclean), parse_st_number(&rclean)) {
                        (Some(a), Some(b)) => match op {
                            ">" => a > b,
                            ">=" => a >= b,
                            "<" => a < b,
                            "<=" => a <= b,
                            _ => false,
                        },
                        _ => false,
                    }
                }
                _ => false,
            };
        }
    }
    if let Some(rest) = trimmed.strip_prefix('!') {
        let lead = raw.find('!').unwrap_or(0) + 1;
        return !eval_condition(
            rest,
            offset + lead,
            source_full,
            ctx,
            ext,
            state,
            readonly,
            depth,
        );
    }
    let val = resolve_cond_atom(
        trimmed,
        offset,
        source_full,
        ctx,
        ext,
        state,
        readonly,
        depth,
    );
    !is_falsy(&val)
}

#[allow(clippy::too_many_arguments)]
fn resolve_cond_atom(
    atom: &str,
    offset: usize,
    source_full: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &MacroExt<'_>,
    state: &mut EvalState,
    readonly: bool,
    depth: u8,
) -> String {
    let t = atom.trim();
    if t.is_empty() {
        return String::new();
    }
    if t.contains("{{") {
        return eval_slice_depth(t, offset, source_full, ctx, ext, state, readonly, depth);
    }
    if let Some(local_name) = t.strip_prefix('.') {
        if !local_name.is_empty() && !local_name.chars().any(char::is_whitespace) {
            return get_local_raw(local_name, ctx).unwrap_or_default();
        }
    }
    if let Some(global_name) = t.strip_prefix('$') {
        if !global_name.is_empty() && !global_name.chars().any(char::is_whitespace) {
            return get_global_raw(global_name, ctx, state).unwrap_or_default();
        }
    }
    if !t.chars().any(char::is_whitespace) {
        let lower = t.to_ascii_lowercase();
        if let Some(spec) = lookup_spec(&lower) {
            if spec.min_args == 0 && !spec.is_delayed && (!readonly || is_readonly_allowed(&lower))
            {
                if let Ok(v) = invoke_builtin(
                    &lower,
                    &[],
                    super::eval::ArgSep::None,
                    offset,
                    source_full,
                    "",
                    ctx,
                    ext,
                    state,
                ) {
                    return v;
                }
            }
        }
    }
    t.to_string()
}

fn split_top_level_op<'a>(s: &'a str, base: usize, op: &str) -> Option<(&'a str, &'a str, usize)> {
    let bytes = s.as_bytes();
    let op_bytes = op.as_bytes();
    let mut i = 0usize;
    let mut brace_depth = 0usize;
    let mut in_quote: Option<u8> = None;

    while i < bytes.len() {
        if let Some(q) = in_quote {
            if bytes[i] == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            in_quote = Some(bytes[i]);
            i += 1;
            continue;
        }
        if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            brace_depth += 1;
            i += 2;
            continue;
        }
        if bytes[i] == b'}' && i + 1 < bytes.len() && bytes[i + 1] == b'}' {
            brace_depth = brace_depth.saturating_sub(1);
            i += 2;
            continue;
        }
        if brace_depth == 0
            && i + op_bytes.len() <= bytes.len()
            && &bytes[i..i + op_bytes.len()] == op_bytes
        {
            if op.len() == 1 && i + 1 < bytes.len() && bytes[i + 1] == b'=' {
                i += 2;
                continue;
            }
            let lhs = s[..i].trim();
            let rhs_raw = &s[i + op_bytes.len()..];
            let rhs = rhs_raw.trim();
            if !lhs.is_empty() && !rhs.is_empty() {
                let rhs_lead = rhs_raw.len() - rhs_raw.trim_start().len();
                return Some((lhs, rhs, base + i + op_bytes.len() + rhs_lead));
            }
        }
        i += 1;
    }
    None
}
