// ST 内建宏分派与参数契约(strictArgs 校验、确定性 pick、骰子/时间/工具/作用域/变量宏)。
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{FixedOffset, Utc};

use crate::parsing::scopes::Scope;

use super::eval::ArgSep;
use super::timefmt::{eval_time_diff, format_datetime_moment_or_chrono};
use super::vars::{
    add_global, add_local, delete_global, delete_local, get_global_raw, get_local_display,
    get_local_raw, get_var_key, has_global, has_local, set_global, set_local, set_var_key,
    EvalState,
};
use super::{MacroCtx, MacroExt};

/// 伪随机递增序号:避免同一纳秒内连续调用 {{random}}/{{roll}} 返回完全相同的值
static RNG_SEQ: AtomicU64 = AtomicU64::new(0);

/// 内部后处理标记(私用区码点,避免与正文冲突)
pub(super) const TRIM_MARKER: &str = "\u{E000}KEDAI_TRIM\u{E001}";
pub(super) const ELSE_MARKER: &str = "\u{E000}KEDAI_ELSE\u{E001}";

/// 宏参数契约(驱动 scoped 块判定与 strictArgs 校验)
#[derive(Clone, Copy)]
pub(super) struct MacroSpec {
    pub min_args: usize,
    pub max_args: Option<usize>,
    pub is_list: bool,
    pub is_delayed: bool,
}

impl MacroSpec {
    pub const fn fixed(n: usize) -> Self {
        Self {
            min_args: n,
            max_args: Some(n),
            is_list: false,
            is_delayed: false,
        }
    }
    pub const fn range(min: usize, max: usize) -> Self {
        Self {
            min_args: min,
            max_args: Some(max),
            is_list: false,
            is_delayed: false,
        }
    }
    pub const fn list(min: usize) -> Self {
        Self {
            min_args: min,
            max_args: None,
            is_list: true,
            is_delayed: false,
        }
    }
    pub const fn delayed(min: usize, max: usize) -> Self {
        Self {
            min_args: min,
            max_args: Some(max),
            is_list: false,
            is_delayed: true,
        }
    }

    /// 检查给定参数个数是否符合严格契约
    pub fn accepts_count(self, n: usize) -> bool {
        if n < self.min_args {
            return false;
        }
        if let Some(max) = self.max_args {
            if n > max {
                return false;
            }
        }
        true
    }

    /// 能否接受 scoped 内容作为额外最后一个参数(ST 契约:list 宏一律不接受)
    pub fn accepts_scoped(self, explicit_args: usize) -> bool {
        if self.is_list {
            return false;
        }
        self.accepts_count(explicit_args + 1)
    }
}

/// 查询已知宏的参数契约(宏名已小写);None 表示未知宏
pub(super) fn lookup_spec(lower: &str) -> Option<MacroSpec> {
    match lower {
        // 条件宏(延迟参数解析)
        "if" => Some(MacroSpec::delayed(1, 3)),
        "else" => Some(MacroSpec::fixed(0)),

        // 零参数名字/卡字段/会话/上限/状态/工具宏
        "char"
        | "character_name"
        | "user"
        | "user_name"
        | "group"
        | "charifnotgroup"
        | "groupnotmuted"
        | "notchar"
        | "user_description"
        | "persona"
        | "personality"
        | "charpersonality"
        | "scenario"
        | "charscenario"
        | "character_description"
        | "chardescription"
        | "description"
        | "mes_example"
        | "mes_example_block"
        | "mesexamples"
        | "mesexamplesraw"
        | "charprompt"
        | "charinstruction"
        | "chardepthprompt"
        | "charcreatornotes"
        | "creatornotes"
        | "charversion"
        | "version"
        | "char_version"
        | "useravatarpath"
        | "charavatarpath"
        | "model"
        | "original"
        | "lastmessage"
        | "mes"
        | "last"
        | "lastmessageid"
        | "lastusermessage"
        | "lastcharmessage"
        | "firstmessage"
        | "first"
        | "firstincludedmessageid"
        | "firstdisplayedmessageid"
        | "lastswipeid"
        | "currentswipeid"
        | "lastgenerationtype"
        | "idleduration"
        | "idle_duration"
        | "allchatrange"
        | "input"
        | "idle"
        | "pipe"
        | "weekday"
        | "isotime"
        | "isodate"
        | "date"
        | "datetime"
        | "maxprompt"
        | "maxprompttokens"
        | "maxcontext"
        | "maxcontexttokens"
        | "maxresponse"
        | "maxresponsetokens"
        | "ismobile" => Some(MacroSpec::fixed(0)),

        // 0 或 1 参(含 scoped {{trim}}...{{/trim}}, {{greeting::N}}, {{banned::word}})
        "newline" | "lf" | "space" | "time" | "roll" | "trim" | "greeting" | "charfirstmessage"
        | "banned" => Some(MacroSpec::range(0, 1)),
        "hasextension" | "datetimeformat" | "reverse" | "outlet" => Some(MacroSpec::fixed(1)),
        "timediff" => Some(MacroSpec::fixed(2)),
        "noop" | "comment" => Some(MacroSpec {
            min_args: 0,
            max_args: None,
            is_list: false,
            is_delayed: false,
        }),

        // 列表宏(不接受 scoped)
        "random" => Some(MacroSpec::list(0)),
        "pick" => Some(MacroSpec::list(1)),

        // ST 18 变量宏 + 别名 + Kedai 既有 var + 小白X/Ny-Gemini 扩展别名(xbgetvar/xbsetvar)
        "getvar" | "xbgetvar" | "var" | "incvar" | "decvar" | "hasvar" | "varexists" | "deletevar"
        | "flushvar" | "getglobalvar" | "xbgetglobalvar" | "incglobalvar" | "decglobalvar" | "hasglobalvar"
        | "globalvarexists" | "deleteglobalvar" | "flushglobalvar" => Some(MacroSpec::fixed(1)),
        "setvar" | "xbsetvar" | "addvar" | "getvarkey" | "getvarindex" | "setglobalvar" | "addglobalvar"
        | "getglobalvarkey" | "getglobalvarindex" => Some(MacroSpec::fixed(2)),
        "setvarkey" | "setvarindex" | "setglobalvarkey" | "setglobalvarindex" => {
            Some(MacroSpec::fixed(3))
        }

        // Kedai 作用域读取/格式化宏(含 YAML 双引号风格 format_*_variable_quoted)
        "get_chat_variable"
        | "get_character_variable"
        | "get_preset_variable"
        | "get_global_variable"
        | "get_message_variable"
        | "format_chat_variable"
        | "format_character_variable"
        | "format_preset_variable"
        | "format_global_variable"
        | "format_message_variable"
        | "format_chat_variable_quoted"
        | "format_character_variable_quoted"
        | "format_preset_variable_quoted"
        | "format_global_variable_quoted"
        | "format_message_variable_quoted" => Some(MacroSpec::range(0, 1)),

        _ => {
            // 兼容旧式 time_UTC+8 / time_UTC-5
            if lower.starts_with("time_utc") {
                Some(MacroSpec::fixed(0))
            } else {
                None
            }
        }
    }
}

/// 宏是否为只读安全(readonly 模式下允许求值)
pub(super) fn is_readonly_allowed(lower: &str) -> bool {
    !matches!(
        lower,
        "setvar"
            | "xbsetvar"
            | "addvar"
            | "incvar"
            | "decvar"
            | "deletevar"
            | "flushvar"
            | "setvarkey"
            | "setvarindex"
            | "setglobalvar"
            | "addglobalvar"
            | "incglobalvar"
            | "decglobalvar"
            | "deleteglobalvar"
            | "flushglobalvar"
            | "setglobalvarkey"
            | "setglobalvarindex"
            | "time"
            | "date"
            | "datetime"
            | "weekday"
            | "isotime"
            | "isodate"
            | "datetimeformat"
            | "idleduration"
            | "idle_duration"
            | "random"
            | "roll"
            | "pick"
    ) && !lower.starts_with("time_utc")
}

/// 执行单个已知宏;返回 `Ok(output)` 或 `Err(())`(契约不符 → 保留原样)。
#[allow(clippy::too_many_arguments)]
pub(super) fn invoke_builtin(
    lower: &str,
    args: &[String],
    arg_sep: ArgSep,
    offset: usize,
    source_full: &str,
    line_indent: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &MacroExt<'_>,
    state: &mut EvalState,
) -> Result<String, ()> {
    let spec = lookup_spec(lower).ok_or(())?;
    if !spec.accepts_count(args.len()) {
        return Err(());
    }

    let out = match lower {
        // 名字类
        "char" | "character_name" | "group" | "charifnotgroup" | "groupnotmuted" => {
            ctx.character_name.to_string()
        }
        "user" | "user_name" | "notchar" => ctx.user_name.to_string(),

        // 卡字段类(展开内嵌 {{char}}/{{user}} 等只读宏,位掩码防自递归)
        "user_description" | "persona" => {
            expand_card_field(1 << 0, ctx.user_description, ctx, ext, state)
        }
        "personality" | "charpersonality" => {
            expand_card_field(1 << 1, ctx.personality, ctx, ext, state)
        }
        "scenario" | "charscenario" => expand_card_field(1 << 2, ctx.scenario, ctx, ext, state),
        "character_description" | "chardescription" | "description" => {
            expand_card_field(1 << 3, ctx.character_description, ctx, ext, state)
        }
        "mes_example" | "mesexamples" | "mesexamplesraw" => {
            expand_card_field(1 << 4, ctx.mes_example, ctx, ext, state)
        }
        "mes_example_block" => {
            if ctx.mes_example.trim().is_empty() {
                String::new()
            } else {
                let body = expand_card_field(1 << 4, ctx.mes_example, ctx, ext, state);
                format!("【对话示例】\n{body}")
            }
        }
        "charprompt" => expand_card_field(1 << 5, ext.char_prompt.unwrap_or(""), ctx, ext, state),
        "charinstruction" => {
            expand_card_field(1 << 6, ext.char_instruction.unwrap_or(""), ctx, ext, state)
        }
        "chardepthprompt" => {
            expand_card_field(1 << 9, ext.char_depth_prompt.unwrap_or(""), ctx, ext, state)
        }
        "charcreatornotes" | "creatornotes" => ext.char_creator_notes.unwrap_or("").to_string(),
        "charfirstmessage" | "greeting" => {
            let idx = args
                .first()
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(0);
            let raw = if idx == 0 {
                ext.char_first_message
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        ctx.history
                            .first()
                            .map(|(_, c)| c.clone())
                            .unwrap_or_default()
                    })
            } else {
                ext.alternate_greetings
                    .get(idx - 1)
                    .cloned()
                    .unwrap_or_default()
            };
            expand_card_field(1 << 7, &raw, ctx, ext, state)
        }
        "charversion" | "version" | "char_version" => ext.char_version.unwrap_or("").to_string(),
        "useravatarpath" => ctx.user_avatar_path.to_string(),
        "charavatarpath" => ctx.char_avatar_path.to_string(),
        "model" => ext.model.unwrap_or("").to_string(),
        "original" => {
            if state.original_consumed {
                String::new()
            } else {
                state.original_consumed = true;
                expand_card_field(1 << 8, ext.original.unwrap_or(""), ctx, ext, state)
            }
        }

        // 聊天/会话类
        "lastmessage" | "mes" | "last" => last_by_role(ctx.history, None),
        "lastusermessage" => last_by_role(ctx.history, Some("user")),
        "lastcharmessage" => last_by_role(ctx.history, Some("assistant")),
        "firstmessage" | "first" => ctx
            .history
            .first()
            .map(|(_, c)| c.clone())
            .unwrap_or_default(),
        "lastmessageid" => {
            if ctx.history.is_empty() {
                String::new()
            } else {
                (ctx.history.len() - 1).to_string()
            }
        }
        "firstincludedmessageid" => {
            if ctx.history.is_empty() {
                String::new()
            } else {
                "0".to_string()
            }
        }
        "firstdisplayedmessageid" => ext
            .first_displayed_message_id
            .map(|id| id.to_string())
            .unwrap_or_else(|| {
                if ctx.history.is_empty() {
                    String::new()
                } else {
                    "0".to_string()
                }
            }),
        "allchatrange" => {
            if ctx.history.is_empty() {
                String::new()
            } else {
                format!("0-{}", ctx.history.len() - 1)
            }
        }
        "lastswipeid" => ctx
            .last_swipe_id
            .map(|n| n.to_string())
            .unwrap_or_else(|| {
                if ctx.history.is_empty() {
                    String::new()
                } else {
                    "1".to_string()
                }
            }),
        "currentswipeid" => ctx
            .current_swipe_id
            .map(|n| n.to_string())
            .unwrap_or_else(|| {
                if ctx.history.is_empty() {
                    String::new()
                } else {
                    "1".to_string()
                }
            }),
        "lastgenerationtype" => ext.last_generation_type.unwrap_or("").to_string(),
        "idleduration" | "idle_duration" => ext.idle_duration.unwrap_or("just now").to_string(),

        // 工具类
        "newline" | "lf" => {
            let n = args
                .first()
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(0, 1000);
            "\n".repeat(n)
        }
        "space" => {
            let n = args
                .first()
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(0, 1000);
            " ".repeat(n)
        }
        "trim" => {
            if let Some(body) = args.first() {
                body.clone()
            } else {
                TRIM_MARKER.to_string()
            }
        }
        "else" => ELSE_MARKER.to_string(),
        "noop" | "comment" | "idle" | "banned" => String::new(),
        "pipe" => ext.pipe.unwrap_or("").to_string(),
        "input" => ctx.user_input.to_string(),
        "reverse" => args[0].chars().rev().collect(),
        "outlet" => ext
            .outlets
            .and_then(|m| m.get(args[0].trim()))
            .cloned()
            .unwrap_or_default(),

        // 时间类
        "time" => {
            if let Some(tz) = args.first() {
                format_time_with_offset(tz, "%H:%M:%S")
            } else {
                now_str("%H:%M:%S")
            }
        }
        "datetime" | "date" => now_str("%Y-%m-%d %H:%M:%S"),
        "weekday" => now_str("%A"),
        "isotime" => now_str("%H:%M"),
        "isodate" => now_str("%Y-%m-%d"),
        "datetimeformat" => format_datetime_moment_or_chrono(args[0].trim()),
        "timediff" => eval_time_diff(&args[0], &args[1]),

        // 上限与状态类
        "maxprompt" | "maxprompttokens" | "maxcontext" | "maxcontexttokens" => {
            ext.max_context.map(|n| n.to_string()).unwrap_or_default()
        }
        "maxresponse" | "maxresponsetokens" => {
            ext.max_response.map(|n| n.to_string()).unwrap_or_default()
        }
        "ismobile" | "hasextension" => "false".to_string(),

        // 随机类
        "random" => eval_random(args, arg_sep),
        "roll" => {
            let spec = args.first().map(String::as_str).unwrap_or("1d20");
            roll(spec).to_string()
        }
        "pick" => eval_pick(args, offset, source_full, ext),

        // Local 变量家族(9) + 小白X 扩展别名
        "getvar" | "xbgetvar" => get_local_display(&args[0], ctx),
        "var" => ctx.vars.get(args[0].trim()).cloned().unwrap_or_default(),
        "setvar" | "xbsetvar" => {
            set_local(&args[0], &args[1], ctx);
            String::new()
        }
        "addvar" => {
            add_local(&args[0], &args[1], ctx);
            String::new()
        }
        "incvar" => add_local(&args[0], "1", ctx),
        "decvar" => add_local(&args[0], "-1", ctx),
        "hasvar" | "varexists" => if has_local(&args[0], ctx) {
            "true"
        } else {
            "false"
        }
        .to_string(),
        "deletevar" | "flushvar" => {
            delete_local(&args[0], ctx);
            String::new()
        }
        "getvarkey" | "getvarindex" => get_var_key(get_local_raw(&args[0], ctx), &args[1]),
        "setvarkey" | "setvarindex" => {
            let updated = set_var_key(get_local_raw(&args[0], ctx), &args[1], &args[2]);
            set_local(&args[0], &updated, ctx);
            String::new()
        }

        // Global 变量家族(9)
        "getglobalvar" | "xbgetglobalvar" => get_global_raw(&args[0], ctx, state).unwrap_or_default(),
        "setglobalvar" => {
            set_global(&args[0], &args[1], ctx, state);
            String::new()
        }
        "addglobalvar" => {
            add_global(&args[0], &args[1], ctx, state);
            String::new()
        }
        "incglobalvar" => add_global(&args[0], "1", ctx, state),
        "decglobalvar" => add_global(&args[0], "-1", ctx, state),
        "hasglobalvar" | "globalvarexists" => if has_global(&args[0], ctx, state) {
            "true"
        } else {
            "false"
        }
        .to_string(),
        "deleteglobalvar" | "flushglobalvar" => {
            delete_global(&args[0], ctx, state);
            String::new()
        }
        "getglobalvarkey" | "getglobalvarindex" => {
            get_var_key(get_global_raw(&args[0], ctx, state), &args[1])
        }
        "setglobalvarkey" | "setglobalvarindex" => {
            let updated = set_var_key(get_global_raw(&args[0], ctx, state), &args[1], &args[2]);
            set_global(&args[0], &updated, ctx, state);
            String::new()
        }

        // Kedai 10 作用域读取/格式化宏
        "get_chat_variable"
        | "get_character_variable"
        | "get_preset_variable"
        | "get_global_variable"
        | "format_chat_variable"
        | "format_character_variable"
        | "format_preset_variable"
        | "format_global_variable" => {
            let (scope, is_format) = match lower {
                "get_chat_variable" => (Scope::Chat, false),
                "get_character_variable" => (Scope::Character, false),
                "get_preset_variable" => (Scope::Preset, false),
                "get_global_variable" => (Scope::Global, false),
                "format_chat_variable" => (Scope::Chat, true),
                "format_character_variable" => (Scope::Character, true),
                "format_preset_variable" => (Scope::Preset, true),
                _ => (Scope::Global, true),
            };
            let p = args.first().map(|s| s.trim()).unwrap_or("");
            if let Some(sv) = ctx.scopes.as_deref() {
                if is_format {
                    sv.format_scope(scope, if p.is_empty() { None } else { Some(p) })
                } else {
                    sv.read_scope(scope, p)
                        .map(|v| crate::parsing::assistant::value_to_display(&v))
                        .unwrap_or_default()
                }
            } else {
                String::new()
            }
        }
        "format_chat_variable_quoted"
        | "format_character_variable_quoted"
        | "format_preset_variable_quoted"
        | "format_global_variable_quoted" => {
            let scope = match lower {
                "format_chat_variable_quoted" => Scope::Chat,
                "format_character_variable_quoted" => Scope::Character,
                "format_preset_variable_quoted" => Scope::Preset,
                _ => Scope::Global,
            };
            let p = args.first().map(|s| s.trim()).filter(|s| !s.is_empty());
            let from_scope = ctx
                .scopes
                .as_deref()
                .map(|sv| sv.format_scope_quoted(scope, p, line_indent))
                .unwrap_or_default();
            if !from_scope.is_empty() || scope != Scope::Chat {
                from_scope
            } else if let Some(av) = ctx.assistant_vars.as_deref() {
                let target = match p {
                    Some(path) => av.get_value(path),
                    None => Some(av.tree()),
                };
                target
                    .map(|v| crate::parsing::scopes::format_value_yaml_quoted(v, line_indent))
                    .unwrap_or_default()
            } else {
                String::new()
            }
        }
        "format_message_variable_quoted" => {
            let p = args.first().map(|s| s.trim()).filter(|s| !s.is_empty());
            let from_scope = ctx
                .scopes
                .as_deref()
                .map(|sv| sv.format_scope_quoted(Scope::Message, p, line_indent))
                .unwrap_or_default();
            if !from_scope.is_empty() {
                from_scope
            } else if let Some(av) = ctx.assistant_vars.as_deref() {
                let target = match p {
                    Some(path) => av.get_value(path),
                    None => Some(av.tree()),
                };
                target
                    .map(|v| crate::parsing::scopes::format_value_yaml_quoted(v, line_indent))
                    .unwrap_or_default()
            } else {
                String::new()
            }
        }
        "get_message_variable" | "format_message_variable" => {
            let is_format = lower.starts_with("format_");
            let p = args.first().map(|s| s.trim()).unwrap_or("");
            if let Some(sv) = ctx.scopes.as_deref() {
                if is_format {
                    sv.format_scope(Scope::Message, if p.is_empty() { None } else { Some(p) })
                } else {
                    sv.read_scope(Scope::Message, p)
                        .map(|v| crate::parsing::assistant::value_to_display(&v))
                        .unwrap_or_default()
                }
            } else if let Some(av) = ctx.assistant_vars.as_deref() {
                av.format(if p.is_empty() { None } else { Some(p) })
            } else {
                String::new()
            }
        }

        _ => {
            if let Some(offset_part) = lower.strip_prefix("time_utc") {
                format_time_with_offset(&format!("UTC{offset_part}"), "%H:%M:%S")
            } else {
                return Err(());
            }
        }
    };
    Ok(out)
}

fn last_by_role(history: &[(String, String)], role: Option<&str>) -> String {
    for (r, c) in history.iter().rev() {
        match role {
            Some(target) if r == target => return c.clone(),
            None => return c.clone(),
            _ => {}
        }
    }
    String::new()
}

/// 拆分单参数随机/选择列表(对齐 ST `core-macros.js:410-422` `readSingleArgsRandomList`):
/// - 若含 `::`(如 `{{random:a::b::c}}`),按 `::` 切分(优先级高于逗号);
/// - 否则按未转义逗号 `,` 切分,并把 `\,` 还原为字面逗号 `,`。
fn split_single_arg_choices(raw: &str) -> Vec<String> {
    if raw.contains("::") {
        return raw
            .split("::")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&',') {
            chars.next();
            cur.push(',');
        } else if ch == ',' {
            let t = cur.trim().to_string();
            if !t.is_empty() {
                out.push(t);
            }
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    let t = cur.trim().to_string();
    if !t.is_empty() {
        out.push(t);
    }
    out
}

fn eval_random(args: &[String], arg_sep: ArgSep) -> String {
    if args.is_empty() {
        return rand_range(0, 1000).to_string();
    }
    if args.len() == 1 {
        let raw = args[0].trim();
        // 单冒号 legacy 数值范围兼容:
        // - `{{random:min,max}}`(非转义逗号、双整数) -> 数值范围
        // - `{{random:N}}`(单正整数) -> 0..N 随机整数
        // 而 `{{random::1,10}}`(双冒号 ::) 严格视作 2 项候选列表 ["1", "10"]!
        if arg_sep == ArgSep::SingleColon && !raw.contains("::") && !raw.contains("\\,") {
            let comma_parts: Vec<&str> = raw.split(',').map(str::trim).collect();
            if comma_parts.len() == 2 {
                if let (Ok(min), Ok(max)) = (
                    comma_parts[0].parse::<i64>(),
                    comma_parts[1].parse::<i64>(),
                ) {
                    return rand_range(min, max).to_string();
                }
            } else if comma_parts.len() == 1 {
                if let Ok(max) = comma_parts[0].parse::<i64>() {
                    if max > 0 {
                        return rand_range(0, max).to_string();
                    }
                }
            }
        }
        let choices = split_single_arg_choices(raw);
        if choices.is_empty() {
            return String::new();
        }
        let idx = rand_range(0, choices.len() as i64) as usize;
        return choices[idx].clone();
    }
    let choices: Vec<&str> = args
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if choices.is_empty() {
        return String::new();
    }
    let idx = rand_range(0, choices.len() as i64) as usize;
    choices[idx].to_string()
}

/// {{pick::a::b::c}} / {{pick:a::b}} / {{pick:a\,b,c}}:基于 (chat_id, source_full, offset, salt) 的确定性选择。
fn eval_pick(args: &[String], offset: usize, source_full: &str, ext: &MacroExt<'_>) -> String {
    let choices: Vec<String> = if args.len() == 1 {
        split_single_arg_choices(&args[0])
    } else {
        args.iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    };
    if choices.is_empty() {
        return String::new();
    }
    let mut h: u64 = 0xcbf29ce484222325;
    let feed = |state: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *state ^= b as u64;
            *state = state.wrapping_mul(0x100000001b3);
        }
        *state ^= 0xff;
        *state = state.wrapping_mul(0x100000001b3);
    };
    feed(&mut h, ext.chat_id.unwrap_or("").as_bytes());
    feed(&mut h, source_full.as_bytes());
    feed(&mut h, &offset.to_le_bytes());
    feed(&mut h, &ext.pick_seed_salt.to_le_bytes());
    // SplitMix64 终混
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58476d1ce4e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d049bb133111eb);
    h ^= h >> 31;
    let idx = (h as usize) % choices.len();
    choices[idx].clone()
}

/// 简化骰子:支持 NdM(+/-x)(如 1d20、2d6+3、1d100-10)
fn roll(spec: &str) -> i64 {
    let s = spec.trim().to_lowercase();
    let (dice_part, mod_part) = match s.find('+') {
        Some(i) => (&s[..i], s[i + 1..].trim().parse::<i64>().unwrap_or(0)),
        None => match s.find('-') {
            Some(i) => (&s[..i], -s[i + 1..].trim().parse::<i64>().unwrap_or(0)),
            None => (s.as_str(), 0),
        },
    };
    let (n_str, m_str) = match dice_part.find('d') {
        Some(i) => (&dice_part[..i], &dice_part[i + 1..]),
        None => ("1", dice_part),
    };
    let n: i64 = n_str.trim().parse().unwrap_or(1).max(1);
    let m: i64 = m_str.trim().parse().unwrap_or(20).max(1);
    let mut total = 0i64;
    for _ in 0..n {
        total += rand_range(1, m + 1);
    }
    total + mod_part
}

fn rand_range(min: i64, max: i64) -> i64 {
    if max <= min {
        return min;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = RNG_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut seed = (now as u64) ^ seq.wrapping_mul(0x9E3779B97F4A7C15) ^ 0x9E3779B97F4A7C15;
    seed = seed
        .wrapping_mul(0x2545F4914F6CDD1D)
        .wrapping_add(0x9E3779B9);
    seed ^= seed >> 30;
    let range = (max - min) as u64;
    min + (seed % range) as i64
}

fn now_str(fmt: &str) -> String {
    chrono::Local::now().format(fmt).to_string()
}

fn format_time_with_offset(tz: &str, fmt: &str) -> String {
    let t = tz.trim().to_ascii_uppercase();
    let offset_str = t
        .strip_prefix("UTC")
        .or_else(|| t.strip_prefix("GMT"))
        .unwrap_or(&t);
    if let Ok(hours) = offset_str.trim().parse::<i32>() {
        if let Some(off) = FixedOffset::east_opt(hours.clamp(-14, 14) * 3600) {
            return Utc::now().with_timezone(&off).format(fmt).to_string();
        }
    }
    now_str(fmt)
}

/// 展开角色卡字段内部嵌套的只读宏({{char}}/{{user}}/<BOT>/<USER>/{{getvar}}等),
/// 通过 EvalState.active_fields 位掩码防止自递归(如 description="{{description}}")死循环。
fn expand_card_field(
    bit: u16,
    raw: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &MacroExt<'_>,
    state: &mut EvalState,
) -> String {
    if (state.active_fields & bit) != 0 {
        return String::new();
    }
    if !raw.contains("{{") && !raw.contains("<USER>") && !raw.contains("<BOT>") {
        return raw.to_string();
    }
    state.active_fields |= bit;
    let pre = super::eval::preprocess_legacy_tags(raw);
    let out = super::eval::eval_slice_depth(&pre, 0, &pre, ctx, ext, state, true, 1);
    state.active_fields &= !bit;
    out
}
