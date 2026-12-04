// STscript 解析与执行引擎(L2 中层 · slash):
// 完整实现 SillyTavern STscript 核心语言子集:
//   - 管道 `|` (传递 {{pipe}} 与隐式位置参数补位) 与断管 `||` (清空管道)
//   - 延迟求值闭包 `{: ... :}` (任意嵌套,词法作用域链)
//   - 命名参数 `key=val` / 位置参数 / 引号与 `\` 转义
//   - 注释 `// ...`、`/# ...`、`/* ... *|` (透传 {{pipe}} 不破坏管道)
//   - 控制流 `/if` (12 规则 + 5 步操作数解析 + `/else`)、`/while` (每轮重算 + 默认 100 轮护栏)、
//     `/times` (0-based `{{timesIndex}}`)、`/run`、`/pass`、`/break` (只断一层)、`/abort` (断全栈)
//   - 作用域变量 `/let`、local `/setvar`/`/getvar`/`/addvar`/`/incvar`/`/decvar`/`/flushvar`
//     与 global `/setglobalvar`/`/getglobalvar`/`/addglobalvar`/`/incglobalvar`/`/decglobalvar`/`/flushglobalvar`
//   - 9 种 STscript 参数类型枚举(仅元数据/补全/文档,运行期不强校验,与上游 SlashCommandExecutor 一致)
use crate::parsing::macros::{expand_macros_with_ext, MacroCtx, MacroExt};
use crate::parsing::scopes::{Scope, ScopeVars};
use serde_json::{json, Value};
use std::collections::HashMap;

use super::registry::{parse_args, split_key_value, SlashRegistry};

pub use super::stscript_parse::{
    parse_command, split_pipeline, ArgValue, ArgumentType, ParsedCommand, PipelineSegment,
};

/// 执行流控制信号:单层 `/break` 仅中止当前循环/闭包,`/abort` 中止整条脚本栈。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Flow {
    Normal(String),
    Break(String),
    Abort(String),
}

impl Flow {
    fn into_value(self) -> String {
        match self {
            Flow::Normal(s) | Flow::Break(s) | Flow::Abort(s) => s,
        }
    }
}

const DEFAULT_WHILE_GUARD: usize = 100;
const MAX_TIMES_GUARD: usize = 10_000;

/// 判断名称是否为 STscript 引擎内建命令(用于区分未知命令 → None)。
pub fn is_builtin_stscript(name: &str) -> bool {
    matches!(
        name,
        "if" | "else"
            | "while"
            | "times"
            | "run"
            | "pass"
            | "break"
            | "abort"
            | "let"
            | "var"
            | "setvar"
            | "getvar"
            | "addvar"
            | "incvar"
            | "decvar"
            | "flushvar"
            | "setglobalvar"
            | "getglobalvar"
            | "addglobalvar"
            | "incglobalvar"
            | "decglobalvar"
            | "flushglobalvar"
            | "trim"
            | "len"
    )
}

/// 入口:通过 STscript 引擎执行脚本文本;若为单条未知命令则返回 None(保持既有契约)。
pub fn execute_stscript(
    registry: &SlashRegistry,
    raw: &str,
    vars: &mut ScopeVars,
) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Some(String::new());
    }
    let segs = split_pipeline(trimmed);
    if segs.is_empty() {
        return Some(String::new());
    }
    // 单条命令且既不是注释、也不是内建 STscript、也未在注册表注册 → 返回 None
    if segs.len() == 1 {
        let parsed = parse_command(&segs[0].raw);
        if !parsed.is_comment
            && parsed.name != "help"
            && !is_builtin_stscript(&parsed.name)
            && !registry.has_command(&parsed.name)
        {
            return None;
        }
    }
    let mut eval = StScriptEvaluator {
        registry,
        vars,
        lexical: vec![HashMap::new()],
        times_index: None,
    };
    Some(eval.eval_pipeline(&segs, String::new()).into_value())
}

struct StScriptEvaluator<'a> {
    registry: &'a SlashRegistry,
    vars: &'a mut ScopeVars,
    lexical: Vec<HashMap<String, Value>>,
    times_index: Option<usize>,
}

impl<'a> StScriptEvaluator<'a> {
    fn eval_pipeline(&mut self, segs: &[PipelineSegment], initial_pipe: String) -> Flow {
        let mut pipe = initial_pipe;
        let mut last_if_result: Option<bool> = None;

        for (idx, seg) in segs.iter().enumerate() {
            let is_last = idx + 1 == segs.len();
            let cmd = parse_command(&seg.raw);
            if cmd.is_comment {
                // 注释透传管道,不改动 pipe 与 last_if_result
                continue;
            }
            let flow = self.eval_command(&cmd, &pipe, &mut last_if_result);
            match flow {
                Flow::Normal(out) => {
                    if is_last {
                        return Flow::Normal(out);
                    }
                    pipe = if seg.pass_pipe { out } else { String::new() };
                }
                Flow::Break(val) => return Flow::Break(val),
                Flow::Abort(val) => return Flow::Abort(val),
            }
        }
        Flow::Normal(pipe)
    }

    fn eval_block(&mut self, src: &str, pipe: String, bindings: Vec<(String, Value)>) -> Flow {
        let mut frame = HashMap::new();
        for (k, v) in bindings {
            frame.insert(k, v);
        }
        self.lexical.push(frame);
        let segs = split_pipeline(src);
        let flow = self.eval_pipeline(&segs, pipe);
        self.lexical.pop();
        flow
    }

    fn eval_command(
        &mut self,
        cmd: &ParsedCommand,
        pipe: &str,
        last_if_result: &mut Option<bool>,
    ) -> Flow {
        let name = cmd.name.as_str();
        if name != "else" {
            *last_if_result = None;
        }
        match name {
            "pass" => {
                let val = self.unnamed_text(cmd, pipe);
                Flow::Normal(val)
            }
            "break" => {
                let val = self
                    .unnamed_text_optional(cmd, pipe)
                    .unwrap_or_else(|| pipe.to_string());
                Flow::Break(val)
            }
            "abort" => {
                let val = self.unnamed_text_optional(cmd, pipe).unwrap_or_default();
                Flow::Abort(val)
            }
            "trim" => {
                let val = self.unnamed_text(cmd, pipe);
                Flow::Normal(val.trim().to_string())
            }
            "len" => {
                let val = self.unnamed_text(cmd, pipe);
                let count = if let Ok(Value::Array(a)) = serde_json::from_str::<Value>(&val) {
                    a.len()
                } else if let Ok(Value::Object(o)) = serde_json::from_str::<Value>(&val) {
                    o.len()
                } else {
                    val.chars().count()
                };
                Flow::Normal(count.to_string())
            }
            "if" => self.cmd_if(cmd, pipe, last_if_result),
            "else" => {
                if *last_if_result == Some(false) {
                    *last_if_result = None;
                    if let Some(body) = cmd.unnamed.first() {
                        return self.run_branch(body, pipe.to_string());
                    }
                }
                Flow::Normal(pipe.to_string())
            }
            "while" => self.cmd_while(cmd, pipe),
            "times" => self.cmd_times(cmd, pipe),
            "run" => self.cmd_run(cmd, pipe),
            "let" => self.cmd_let(cmd, pipe),
            "var" | "setvar" => self.cmd_setvar(cmd, pipe, false),
            "setglobalvar" => self.cmd_setvar(cmd, pipe, true),
            "getvar" => self.cmd_getvar(cmd, pipe, false),
            "getglobalvar" => self.cmd_getvar(cmd, pipe, true),
            "addvar" => self.cmd_addvar(cmd, pipe, false),
            "addglobalvar" => self.cmd_addvar(cmd, pipe, true),
            "incvar" => self.cmd_inc_dec(cmd, pipe, false, 1.0),
            "decvar" => self.cmd_inc_dec(cmd, pipe, false, -1.0),
            "incglobalvar" => self.cmd_inc_dec(cmd, pipe, true, 1.0),
            "decglobalvar" => self.cmd_inc_dec(cmd, pipe, true, -1.0),
            "flushvar" => self.cmd_flushvar(cmd, pipe, false),
            "flushglobalvar" => self.cmd_flushvar(cmd, pipe, true),
            "help" => Flow::Normal(self.registry.help_text()),
            _ => {
                // 委托注册表命令(含 /echo 与外部扩展命令)
                let expanded_args = if cmd.raw_args.is_empty() {
                    pipe.to_string()
                } else {
                    self.expand_text(&cmd.raw_args, pipe)
                };
                if let Some(out) = self
                    .registry
                    .execute_registered(name, &expanded_args, self.vars)
                {
                    Flow::Normal(out)
                } else {
                    Flow::Normal(String::new())
                }
            }
        }
    }

    fn cmd_if(
        &mut self,
        cmd: &ParsedCommand,
        pipe: &str,
        last_if_result: &mut Option<bool>,
    ) -> Flow {
        let left_raw = self.named_text(cmd, "left", pipe).unwrap_or_default();
        let right_raw = self.named_text(cmd, "right", pipe).unwrap_or_default();
        let rule = self
            .named_text(cmd, "rule", pipe)
            .unwrap_or_else(|| "eq".into())
            .to_ascii_lowercase();
        let cond = self.eval_condition(&left_raw, &right_raw, &rule);
        *last_if_result = Some(cond);
        if cond {
            if let Some(body) = cmd.unnamed.first() {
                return self.run_branch(body, pipe.to_string());
            }
            Flow::Normal(String::new())
        } else if let Some(else_branch) = cmd
            .named
            .iter()
            .rev()
            .find(|(k, _)| k == "else")
            .map(|(_, v)| v.clone())
        {
            self.run_branch(&else_branch, pipe.to_string())
        } else {
            Flow::Normal(String::new())
        }
    }

    fn cmd_while(&mut self, cmd: &ParsedCommand, pipe: &str) -> Flow {
        let guard_on = self
            .named_text(cmd, "guard", pipe)
            .map(|g| !matches!(g.to_ascii_lowercase().as_str(), "off" | "false" | "0"))
            .unwrap_or(true);
        let left_expr = cmd
            .named
            .iter()
            .rev()
            .find(|(k, _)| k == "left")
            .map(|(_, v)| v.as_str().to_string())
            .unwrap_or_default();
        let right_expr = cmd
            .named
            .iter()
            .rev()
            .find(|(k, _)| k == "right")
            .map(|(_, v)| v.as_str().to_string())
            .unwrap_or_default();
        let rule_expr = cmd
            .named
            .iter()
            .rev()
            .find(|(k, _)| k == "rule")
            .map(|(_, v)| v.as_str().to_string())
            .unwrap_or_else(|| "eq".into());
        let Some(body) = cmd.unnamed.first().cloned() else {
            return Flow::Normal(String::new());
        };
        let mut iter = 0usize;
        let mut last = pipe.to_string();
        loop {
            if guard_on && iter >= DEFAULT_WHILE_GUARD {
                break;
            }
            if iter >= MAX_TIMES_GUARD {
                break;
            }
            let l = self.expand_text(&left_expr, &last);
            let r = self.expand_text(&right_expr, &last);
            let rule = self.expand_text(&rule_expr, &last).to_ascii_lowercase();
            if !self.eval_condition(&l, &r, &rule) {
                break;
            }
            match self.run_branch(&body, last.clone()) {
                Flow::Normal(out) => last = out,
                // 单层 break 只跳出本层 while,不向外传播
                Flow::Break(val) => {
                    last = val;
                    break;
                }
                Flow::Abort(val) => return Flow::Abort(val),
            }
            iter += 1;
        }
        Flow::Normal(last)
    }

    fn cmd_times(&mut self, cmd: &ParsedCommand, pipe: &str) -> Flow {
        if cmd.unnamed.len() < 2 {
            return Flow::Normal(String::new());
        }
        let count_s = self.expand_text(cmd.unnamed[0].as_str(), pipe);
        let count: usize = count_s
            .trim()
            .parse::<usize>()
            .unwrap_or(0)
            .min(MAX_TIMES_GUARD);
        let body = cmd.unnamed[1].clone();
        let prev_idx = self.times_index;
        let mut last = pipe.to_string();
        for i in 0..count {
            self.times_index = Some(i);
            match self.run_branch(&body, last.clone()) {
                Flow::Normal(out) => last = out,
                Flow::Break(val) => {
                    last = val;
                    break;
                }
                Flow::Abort(val) => {
                    self.times_index = prev_idx;
                    return Flow::Abort(val);
                }
            }
        }
        self.times_index = prev_idx;
        Flow::Normal(last)
    }

    fn cmd_run(&mut self, cmd: &ParsedCommand, pipe: &str) -> Flow {
        let Some(target) = cmd.unnamed.first() else {
            return Flow::Normal(String::new());
        };
        let closure_src = if target.is_closure() {
            target.as_str().to_string()
        } else {
            let name = self.expand_text(target.as_str(), pipe);
            if let Some(v) = self.read_lexical(name.trim()) {
                v.as_str().unwrap_or("").to_string()
            } else {
                name
            }
        };
        if closure_src.trim().is_empty() {
            return Flow::Normal(String::new());
        }
        let bindings: Vec<(String, Value)> = cmd
            .named
            .iter()
            .map(|(k, v)| {
                let s = if v.is_closure() {
                    v.as_str().to_string()
                } else {
                    self.expand_text(v.as_str(), pipe)
                };
                (k.clone(), Value::String(s))
            })
            .collect();
        match self.eval_block(&closure_src, pipe.to_string(), bindings) {
            Flow::Normal(s) | Flow::Break(s) => Flow::Normal(s),
            Flow::Abort(s) => Flow::Abort(s),
        }
    }

    fn cmd_let(&mut self, cmd: &ParsedCommand, pipe: &str) -> Flow {
        let (key, val) = if let Some(k) = self.named_text(cmd, "key", pipe) {
            let v = match cmd.unnamed.first() {
                Some(ArgValue::Closure(c)) => c.clone(),
                Some(_) => self.unnamed_text(cmd, pipe),
                None => pipe.to_string(),
            };
            (k, v)
        } else if let Some(first) = cmd.unnamed.first() {
            let k = self.expand_text(first.as_str(), pipe);
            let v = match cmd.unnamed.get(1) {
                Some(ArgValue::Closure(c)) => c.clone(),
                Some(_) => {
                    let rest: Vec<String> = cmd.unnamed[1..]
                        .iter()
                        .map(|a| self.expand_text(a.as_str(), pipe))
                        .collect();
                    let joined = rest.join(" ");
                    joined
                        .strip_prefix("::")
                        .map(|s| s.trim().to_string())
                        .unwrap_or(joined)
                }
                None => pipe.to_string(),
            };
            (k, v)
        } else {
            return Flow::Normal(String::new());
        };
        if let Some(frame) = self.lexical.last_mut() {
            frame.insert(key.trim().to_string(), Value::String(val.clone()));
        }
        Flow::Normal(val)
    }

    fn cmd_setvar(&mut self, cmd: &ParsedCommand, pipe: &str, force_global: bool) -> Flow {
        // 兼容两种写法:
        //   1) STscript: /setvar key=hp 100 或 /setvar key=hp (读取 {{pipe}})
        //   2) Kedai 既有: /var level :: 42 或 /setvar name :: kedai
        let (key, value, is_legacy) = if let Some(k) = self.named_text(cmd, "key", pipe) {
            let v = self
                .unnamed_text_optional(cmd, pipe)
                .unwrap_or_else(|| pipe.to_string());
            (k, v, false)
        } else {
            let expanded = self.expand_text(&cmd.raw_args, pipe);
            let tokens = parse_args(&expanded);
            if tokens.iter().any(|t| t == "::" || t == "=") {
                let (k, v) = split_key_value(&tokens);
                (k, v, true)
            } else if !tokens.is_empty() {
                let k = tokens[0].clone();
                let v = if tokens.len() > 1 {
                    tokens[1..].join(" ")
                } else {
                    pipe.to_string()
                };
                (k, v, false)
            } else {
                (String::new(), String::new(), true)
            }
        };
        if key.is_empty() {
            return Flow::Normal("/var 用法: /var <key> :: <value>(写入 global 作用域)".into());
        }
        if force_global || is_legacy {
            write_scope_key(self.vars, Scope::Global, &key, json!(value));
        } else {
            write_scope_key(self.vars, Scope::Chat, &key, json!(value));
        }
        if is_legacy {
            Flow::Normal(format!("已设置 {key}"))
        } else {
            Flow::Normal(value)
        }
    }

    fn cmd_getvar(&mut self, cmd: &ParsedCommand, pipe: &str, force_global: bool) -> Flow {
        let key = self
            .named_text(cmd, "key", pipe)
            .or_else(|| self.unnamed_text_optional(cmd, pipe))
            .unwrap_or_default();
        let key = key.trim();
        if key.is_empty() {
            return Flow::Normal("/getvar 用法: /getvar <key>".into());
        }
        let val = if force_global {
            self.vars
                .scope_data(Scope::Global, "")
                .and_then(|v| v.as_object())
                .and_then(|o| o.get(key))
                .cloned()
        } else {
            self.read_lexical(key)
                .cloned()
                .or_else(|| self.vars.view(key))
        };
        Flow::Normal(val.map(value_to_string).unwrap_or_default())
    }

    fn cmd_addvar(&mut self, cmd: &ParsedCommand, pipe: &str, force_global: bool) -> Flow {
        let (key, delta_s, is_legacy) = if let Some(k) = self.named_text(cmd, "key", pipe) {
            let v = self
                .unnamed_text_optional(cmd, pipe)
                .unwrap_or_else(|| pipe.to_string());
            (k, v, false)
        } else {
            let expanded = self.expand_text(&cmd.raw_args, pipe);
            let tokens = parse_args(&expanded);
            if tokens.iter().any(|t| t == "::" || t == "=") {
                let (k, v) = split_key_value(&tokens);
                (k, v, true)
            } else if !tokens.is_empty() {
                let k = tokens[0].clone();
                let v = if tokens.len() > 1 {
                    tokens[1..].join(" ")
                } else {
                    pipe.to_string()
                };
                (k, v, false)
            } else {
                (String::new(), String::new(), true)
            }
        };
        if key.is_empty() {
            return Flow::Normal("/addvar 用法: /addvar <key> :: <数值>(global 数值累加)".into());
        }
        let delta: f64 = match delta_s.trim().parse() {
            Ok(n) => n,
            Err(_) => return Flow::Normal(format!("/addvar: 「{delta_s}」不是有效数值")),
        };
        let scope = if force_global || is_legacy {
            Scope::Global
        } else {
            Scope::Chat
        };
        let current = if !force_global && !is_legacy {
            self.read_lexical(&key)
                .and_then(value_to_f64)
                .or_else(|| self.vars.view(&key).and_then(|v| value_to_f64(&v)))
                .unwrap_or(0.0)
        } else {
            self.vars
                .view(&key)
                .and_then(|v| value_to_f64(&v))
                .unwrap_or(0.0)
        };
        let next = current + delta;
        if !force_global && !is_legacy && self.update_lexical(&key, Value::String(format_num(next)))
        {
            return Flow::Normal(format_num(next));
        }
        write_scope_key(self.vars, scope, &key, json!(next));
        if is_legacy {
            Flow::Normal(format!("{key} = {next}"))
        } else {
            Flow::Normal(format_num(next))
        }
    }

    fn cmd_inc_dec(
        &mut self,
        cmd: &ParsedCommand,
        pipe: &str,
        force_global: bool,
        step: f64,
    ) -> Flow {
        let key = self
            .named_text(cmd, "key", pipe)
            .or_else(|| self.unnamed_text_optional(cmd, pipe))
            .unwrap_or_default();
        let key = key.trim();
        if key.is_empty() {
            return Flow::Normal(String::new());
        }
        let scope = if force_global {
            Scope::Global
        } else {
            Scope::Chat
        };
        let cur = if force_global {
            self.vars
                .scope_data(Scope::Global, "")
                .and_then(|v| v.as_object())
                .and_then(|o| o.get(key))
                .and_then(value_to_f64)
                .unwrap_or(0.0)
        } else {
            self.read_lexical(key)
                .and_then(value_to_f64)
                .or_else(|| self.vars.view(key).and_then(|v| value_to_f64(&v)))
                .unwrap_or(0.0)
        };
        let next = cur + step;
        if !force_global && self.update_lexical(key, Value::String(format_num(next))) {
            return Flow::Normal(format_num(next));
        }
        write_scope_key(self.vars, scope, key, json!(next));
        Flow::Normal(format_num(next))
    }

    fn cmd_flushvar(&mut self, cmd: &ParsedCommand, pipe: &str, force_global: bool) -> Flow {
        let key = self
            .named_text(cmd, "key", pipe)
            .or_else(|| self.unnamed_text_optional(cmd, pipe))
            .unwrap_or_default();
        let key = key.trim();
        if !key.is_empty() {
            let scope = if force_global {
                Scope::Global
            } else {
                Scope::Chat
            };
            self.vars.delete(scope, key);
        }
        Flow::Normal(String::new())
    }

    fn run_branch(&mut self, branch: &ArgValue, pipe: String) -> Flow {
        let src = branch.as_str();
        self.eval_block(src, pipe, Vec::new())
    }

    fn named_text(&mut self, cmd: &ParsedCommand, key: &str, pipe: &str) -> Option<String> {
        let v = cmd.named.iter().rev().find(|(k, _)| k == key)?.1.as_str();
        Some(self.expand_text(v, pipe))
    }

    fn unnamed_text_optional(&mut self, cmd: &ParsedCommand, pipe: &str) -> Option<String> {
        if cmd.unnamed.is_empty() {
            return None;
        }
        let joined: Vec<String> = cmd
            .unnamed
            .iter()
            .map(|a| self.expand_text(a.as_str(), pipe))
            .collect();
        Some(joined.join(" "))
    }

    fn unnamed_text(&mut self, cmd: &ParsedCommand, pipe: &str) -> String {
        self.unnamed_text_optional(cmd, pipe)
            .unwrap_or_else(|| pipe.to_string())
    }

    fn expand_text(&mut self, text: &str, pipe: &str) -> String {
        let mut s = text.to_string();
        if let Some(idx) = self.times_index {
            if s.contains("{{timesIndex}}") || s.contains("{{timesindex}}") {
                s = s
                    .replace("{{timesIndex}}", &idx.to_string())
                    .replace("{{timesindex}}", &idx.to_string());
            }
        }
        if !s.contains("{{") {
            return s;
        }
        // 把词法 /let 变量临时映射进 MacroCtx.vars(不落到持久 ScopeVars)
        let mut local_map: HashMap<String, String> = HashMap::new();
        for frame in &self.lexical {
            for (k, v) in frame {
                local_map.insert(k.clone(), value_to_string(v.clone()));
            }
        }
        let mut ctx = MacroCtx {
            character_name: "",
            character_description: "",
            user_name: "",
            user_description: "",
            personality: "",
            scenario: "",
            mes_example: "",
            user_input: "",
            history: &[],
            vars: &mut local_map,
            assistant_vars: None,
            scopes: Some(self.vars),
        };
        let ext = MacroExt {
            pipe: Some(pipe),
            ..Default::default()
        };
        expand_macros_with_ext(&s, &mut ctx, &ext, false)
    }

    fn read_lexical(&self, key: &str) -> Option<&Value> {
        for frame in self.lexical.iter().rev() {
            if let Some(v) = frame.get(key) {
                return Some(v);
            }
        }
        None
    }

    fn update_lexical(&mut self, key: &str, value: Value) -> bool {
        for frame in self.lexical.iter_mut().rev() {
            if frame.contains_key(key) {
                frame.insert(key.to_string(), value);
                return true;
            }
        }
        false
    }

    /// STscript 5 步操作数解析链:
    /// 1. 数字字面量 → 2. 词法 `/let` 变量 → 3. local(chat) 变量 → 4. global 变量 → 5. 字符串字面量
    fn resolve_operand(&self, raw: &str) -> String {
        let t = raw.trim();
        if t.parse::<f64>().is_ok() {
            return t.to_string();
        }
        if let Some(v) = self.read_lexical(t) {
            return value_to_string(v.clone());
        }
        if let Some(v) = self
            .vars
            .scope_data(Scope::Chat, "")
            .and_then(|d| d.as_object())
            .and_then(|o| o.get(t))
        {
            return value_to_string(v.clone());
        }
        if let Some(v) = self
            .vars
            .scope_data(Scope::Global, "")
            .and_then(|d| d.as_object())
            .and_then(|o| o.get(t))
        {
            return value_to_string(v.clone());
        }
        t.to_string()
    }

    fn eval_condition(&self, left_raw: &str, right_raw: &str, rule: &str) -> bool {
        let l = self.resolve_operand(left_raw);
        let r = self.resolve_operand(right_raw);
        let ln = l.trim().parse::<f64>().ok();
        let rn = r.trim().parse::<f64>().ok();
        match rule {
            "eq" | "==" => match (ln, rn) {
                (Some(a), Some(b)) => (a - b).abs() < f64::EPSILON,
                _ => l == r,
            },
            "neq" | "!=" => match (ln, rn) {
                (Some(a), Some(b)) => (a - b).abs() >= f64::EPSILON,
                _ => l != r,
            },
            "gt" | ">" => match (ln, rn) {
                (Some(a), Some(b)) => a > b,
                _ => l > r,
            },
            "gte" | ">=" => match (ln, rn) {
                (Some(a), Some(b)) => a >= b,
                _ => l >= r,
            },
            "lt" | "<" => match (ln, rn) {
                (Some(a), Some(b)) => a < b,
                _ => l < r,
            },
            "lte" | "<=" => match (ln, rn) {
                (Some(a), Some(b)) => a <= b,
                _ => l <= r,
            },
            "in" => contains_operand(&r, &l),
            "nin" => !contains_operand(&r, &l),
            "not" => !is_truthy(&l),
            "and" => is_truthy(&l) && is_truthy(&r),
            "or" => is_truthy(&l) || is_truthy(&r),
            "xor" => is_truthy(&l) ^ is_truthy(&r),
            _ => false,
        }
    }
}

fn contains_operand(container: &str, needle: &str) -> bool {
    if let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(container) {
        return arr.iter().any(|v| value_to_string(v.clone()) == needle);
    }
    container.to_lowercase().contains(&needle.to_lowercase())
}

fn is_truthy(s: &str) -> bool {
    let t = s.trim().to_ascii_lowercase();
    !matches!(
        t.as_str(),
        "" | "false" | "0" | "off" | "no" | "null" | "undefined"
    )
}

fn value_to_string(v: Value) -> String {
    match v {
        Value::String(s) => s,
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn value_to_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

fn format_num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < (i64::MAX as f64) {
        format!("{}", n as i64)
    } else {
        n.to_string()
    }
}

fn write_scope_key(vars: &mut ScopeVars, scope: Scope, key: &str, value: Value) {
    let mut obj = vars
        .scope_data(scope, "")
        .cloned()
        .filter(|v| v.is_object())
        .unwrap_or_else(|| json!({}));
    if let Some(o) = obj.as_object_mut() {
        o.insert(key.to_string(), value);
    }
    vars.with_scope(scope, "", obj);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_script(script: &str) -> String {
        let reg = SlashRegistry::new();
        let mut vars = ScopeVars::new();
        execute_stscript(&reg, script, &mut vars).expect("应执行成功")
    }

    #[test]
    fn pipe_and_pipe_break_and_comments_work() {
        assert_eq!(
            run_script("/pass hello | /echo {{pipe}} world"),
            "hello world"
        );
        assert_eq!(run_script("/pass hello | /echo"), "hello");
        // || 断管清空管道
        assert_eq!(run_script("/pass hello || /echo [{{pipe}}]"), "[]");
        // 注释不破坏管道
        assert_eq!(
            run_script("/pass keep | // 行注释 | /* 块注释 *| /echo {{pipe}}!"),
            "keep!"
        );
    }

    #[test]
    fn if_else_all_rules_and_operand_resolution() {
        let reg = SlashRegistry::new();
        let mut vars = ScopeVars::new();
        let out = execute_stscript(
            &reg,
            "/let hp 80 | /if left=hp right=50 rule=gt else={: /pass low :} {: /pass high :}",
            &mut vars,
        )
        .unwrap();
        assert_eq!(out, "high");

        let out2 = execute_stscript(
            &reg,
            "/if left=abc right=ABCDEF rule=in {: /pass hit :} | /else {: /pass miss :}",
            &mut vars,
        )
        .unwrap();
        assert_eq!(out2, "hit");

        let out3 = execute_stscript(
            &reg,
            "/if left=1 right=2 rule=eq {: /pass yes :} | /else {: /pass fallback :}",
            &mut vars,
        )
        .unwrap();
        assert_eq!(out3, "fallback");
    }

    #[test]
    fn while_reevaluates_condition_and_guards_at_100() {
        let reg = SlashRegistry::new();
        let mut vars = ScopeVars::new();
        let out = execute_stscript(
            &reg,
            "/let i 0 | /while left=i right=5 rule=lt {: /incvar i :} | /getvar i",
            &mut vars,
        )
        .unwrap();
        assert_eq!(out, "5");

        // 无限循环默认 100 轮护栏自动中止
        let mut vars2 = ScopeVars::new();
        let capped = execute_stscript(
            &reg,
            "/let n 0 | /while left=1 right=1 rule=eq {: /incvar n :} | /getvar n",
            &mut vars2,
        )
        .unwrap();
        assert_eq!(capped, "100");
    }

    #[test]
    fn times_injects_zero_based_index_and_break_only_exits_inner_loop() {
        let reg = SlashRegistry::new();
        let mut vars = ScopeVars::new();
        // 外层 3 次,内层在 timesIndex==1 时 break → 外层照常完成 3 轮(总计 3 次累加)
        let out = execute_stscript(
            &reg,
            "/let total 0 | /times 3 {: /times 5 {: /if left={{timesIndex}} right=1 rule=eq {: /break :} | /incvar total :} :} | /getvar total",
            &mut vars,
        )
        .unwrap();
        assert_eq!(out, "3");
    }

    #[test]
    fn run_closure_binds_named_params_and_abort_exits_all() {
        let reg = SlashRegistry::new();
        let mut vars = ScopeVars::new();
        let out = execute_stscript(
            &reg,
            "/let greet {: /pass Hi {{getvar::who}}! :} | /run greet who=千夏",
            &mut vars,
        )
        .unwrap();
        assert_eq!(out, "Hi 千夏!");

        let aborted = execute_stscript(
            &reg,
            "/times 5 {: /if left={{timesIndex}} right=2 rule=eq {: /abort stopped :} :} | /echo never",
            &mut vars,
        )
        .unwrap();
        assert_eq!(aborted, "stopped");
    }
}
