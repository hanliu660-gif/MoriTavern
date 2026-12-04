// STscript 词法与语法解析(L2 中层 · slash):管道 | / ||、闭包 {: :}、命名/位置参数与 /* *| 注释。
use serde::Serialize;

/// STscript 9 种参数类型(与上游 ARGUMENT_TYPE 全集对齐;仅元数据用途,运行期不强转型)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ArgumentType {
    String,
    Number,
    Range,
    Boolean,
    VariableName,
    Closure,
    Subcommand,
    List,
    Dictionary,
}

/// 管道切分段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineSegment {
    pub raw: String,
    /// `|` → true(传管道);`||` 或末尾 → false(断管)
    pub pass_pipe: bool,
}

/// 参数值:普通文本(执行前展开宏)或延迟求值闭包(调用时才展开执行)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgValue {
    Text(String),
    Closure(String),
}

impl ArgValue {
    pub fn as_str(&self) -> &str {
        match self {
            ArgValue::Text(s) | ArgValue::Closure(s) => s.as_str(),
        }
    }

    pub fn is_closure(&self) -> bool {
        matches!(self, ArgValue::Closure(_))
    }
}

/// 单条已解析命令。
#[derive(Debug, Clone)]
pub struct ParsedCommand {
    pub name: String,
    pub named: Vec<(String, ArgValue)>,
    pub unnamed: Vec<ArgValue>,
    pub raw_args: String,
    pub is_comment: bool,
}

/// 剥离 STscript 块注释 `/* ... *|`(字符串与闭包外),保留其余字符。
fn strip_block_comments(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    let mut quote: Option<char> = None;
    let mut closure_depth = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' && i + 1 < chars.len() {
            out.push(ch);
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if let Some(q) = quote {
            out.push(ch);
            if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '{' && i + 1 < chars.len() && chars[i + 1] == ':' {
            closure_depth += 1;
            out.push('{');
            out.push(':');
            i += 2;
            continue;
        }
        if closure_depth > 0 && ch == ':' && i + 1 < chars.len() && chars[i + 1] == '}' {
            closure_depth -= 1;
            out.push(':');
            out.push('}');
            i += 2;
            continue;
        }
        if closure_depth == 0 {
            if ch == '"' || ch == '\'' {
                quote = Some(ch);
                out.push(ch);
                i += 1;
                continue;
            }
            if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '|') {
                    i += 1;
                }
                i = (i + 2).min(chars.len());
                continue;
            }
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// 按顶层 `|` 与 `||` 切分 STscript 管道(忽略引号、闭包 `{: ... :}` 与反斜杠转义)。
pub fn split_pipeline(src: &str) -> Vec<PipelineSegment> {
    let cleaned = strip_block_comments(src);
    let chars: Vec<char> = cleaned.chars().collect();
    let mut segs = Vec::new();
    let mut cur = String::new();
    let mut i = 0;
    let mut quote: Option<char> = None;
    let mut closure_depth = 0usize;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' && i + 1 < chars.len() {
            let next = chars[i + 1];
            if closure_depth == 0 && next == '|' {
                cur.push('|');
                i += 2;
                continue;
            }
            cur.push(ch);
            cur.push(next);
            i += 2;
            continue;
        }
        if let Some(q) = quote {
            cur.push(ch);
            if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if ch == '{' && i + 1 < chars.len() && chars[i + 1] == ':' {
            closure_depth += 1;
            cur.push('{');
            cur.push(':');
            i += 2;
            continue;
        }
        if closure_depth > 0 && ch == ':' && i + 1 < chars.len() && chars[i + 1] == '}' {
            closure_depth -= 1;
            cur.push(':');
            cur.push('}');
            i += 2;
            continue;
        }
        if closure_depth == 0 {
            if ch == '"' || ch == '\'' {
                quote = Some(ch);
                cur.push(ch);
                i += 1;
                continue;
            }
            if ch == '|' {
                let is_break = i + 1 < chars.len() && chars[i + 1] == '|';
                let trimmed = cur.trim().to_string();
                if !trimmed.is_empty() {
                    segs.push(PipelineSegment {
                        raw: trimmed,
                        pass_pipe: !is_break,
                    });
                }
                cur.clear();
                i += if is_break { 2 } else { 1 };
                continue;
            }
        }
        cur.push(ch);
        i += 1;
    }
    let trimmed = cur.trim().to_string();
    if !trimmed.is_empty() {
        segs.push(PipelineSegment {
            raw: trimmed,
            pass_pipe: false,
        });
    }
    segs
}

/// 解析单条命令:支持 `//` / `/#` 注释、`/name`、`key=value`、`key={: ... :}`、位置参数与闭包。
pub fn parse_command(raw: &str) -> ParsedCommand {
    let trimmed = raw.trim();
    if trimmed.starts_with("//") || trimmed.starts_with("/#") {
        return ParsedCommand {
            name: String::new(),
            named: Vec::new(),
            unnamed: Vec::new(),
            raw_args: String::new(),
            is_comment: true,
        };
    }
    let (head, rest) = match trimmed.find(char::is_whitespace) {
        Some(i) => (&trimmed[..i], trimmed[i..].trim()),
        None => (trimmed, ""),
    };
    let name = head.trim_start_matches('/').to_ascii_lowercase();
    let (named, unnamed) = parse_command_args(rest);
    ParsedCommand {
        name,
        named,
        unnamed,
        raw_args: rest.to_string(),
        is_comment: false,
    }
}

/// 解析命令参数串为 (命名参数列表, 位置参数列表);闭包保持未展开原文。
fn parse_command_args(rest: &str) -> (Vec<(String, ArgValue)>, Vec<ArgValue>) {
    let chars: Vec<char> = rest.chars().collect();
    let mut named: Vec<(String, ArgValue)> = Vec::new();
    let mut unnamed: Vec<ArgValue> = Vec::new();
    let mut i = 0;

    while i < chars.len() {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        // 顶层闭包位置参数 `{: ... :}`
        if chars[i] == '{' && i + 1 < chars.len() && chars[i + 1] == ':' {
            let (body, next_i) = read_closure(&chars, i);
            unnamed.push(ArgValue::Closure(body));
            i = next_i;
            continue;
        }
        // 顶层引号位置参数
        if chars[i] == '"' || chars[i] == '\'' {
            let (s, next_i) = read_quoted(&chars, i);
            unnamed.push(ArgValue::Text(s));
            i = next_i;
            continue;
        }
        // 检查是否为 `key=value` 命名参数(key 由字母/数字/下划线/短横线组成)
        if let Some((key, val_start)) = try_read_named_key(&chars, i) {
            i = val_start;
            let val =
                if i < chars.len() && chars[i] == '{' && i + 1 < chars.len() && chars[i + 1] == ':'
                {
                    let (body, next_i) = read_closure(&chars, i);
                    i = next_i;
                    ArgValue::Closure(body)
                } else if i < chars.len() && (chars[i] == '"' || chars[i] == '\'') {
                    let (s, next_i) = read_quoted(&chars, i);
                    i = next_i;
                    ArgValue::Text(s)
                } else {
                    let (s, next_i) = read_bare_token(&chars, i);
                    i = next_i;
                    ArgValue::Text(s)
                };
            named.push((key, val));
            continue;
        }
        // 普通位置 token
        let (s, next_i) = read_bare_token(&chars, i);
        unnamed.push(ArgValue::Text(s));
        i = next_i;
    }
    (named, unnamed)
}

fn try_read_named_key(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut i = start;
    if i >= chars.len() || !(chars[i].is_ascii_alphabetic() || chars[i] == '_') {
        return None;
    }
    while i < chars.len()
        && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '-')
    {
        i += 1;
    }
    if i < chars.len() && chars[i] == '=' {
        let key: String = chars[start..i].iter().collect();
        return Some((key.to_ascii_lowercase(), i + 1));
    }
    None
}

fn read_closure(chars: &[char], start: usize) -> (String, usize) {
    let mut i = start + 2; // skip "{:"
    let mut depth = 1usize;
    let mut body = String::new();
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            body.push(chars[i]);
            body.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if chars[i] == '{' && i + 1 < chars.len() && chars[i + 1] == ':' {
            depth += 1;
            body.push('{');
            body.push(':');
            i += 2;
            continue;
        }
        if chars[i] == ':' && i + 1 < chars.len() && chars[i + 1] == '}' {
            depth -= 1;
            if depth == 0 {
                return (body.trim().to_string(), i + 2);
            }
            body.push(':');
            body.push('}');
            i += 2;
            continue;
        }
        body.push(chars[i]);
        i += 1;
    }
    (body.trim().to_string(), chars.len())
}

fn read_quoted(chars: &[char], start: usize) -> (String, usize) {
    let q = chars[start];
    let mut i = start + 1;
    let mut out = String::new();
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if chars[i] == q {
            return (out, i + 1);
        }
        out.push(chars[i]);
        i += 1;
    }
    (out, chars.len())
}

fn read_bare_token(chars: &[char], start: usize) -> (String, usize) {
    let mut i = start;
    let mut out = String::new();
    while i < chars.len() && !chars[i].is_whitespace() {
        if chars[i] == '\\' && i + 1 < chars.len() {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    (out, i)
}
