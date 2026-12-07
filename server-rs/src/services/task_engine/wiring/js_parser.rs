use super::html_resolve::take_quoted_body;

/// 一条静态导入描述(只保留判定所需字段)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ImportRef {
    pub specifier: String,
    pub named: Vec<String>,
    pub has_default: bool,
    pub has_namespace: bool,
    pub type_only: bool,
}

/// 提取静态 import / `export ... from` 语句。
///
/// 支持跨行 `import {\n a,\n b\n} from "./x"`;动态 `import()` 与注释里的伪导入
/// 不参与判定。`has_namespace` 仅用于语义完整,名字比对对命名空间导入自然跳过。
pub(crate) fn parse_imports(text: &str) -> Vec<ImportRef> {
    let cleaned = strip_js_comments(text);
    let lines: Vec<&str> = cleaned.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let trimmed = lines[i].trim_start();
        if !is_import_start(trimmed) && !is_export_from_start(trimmed) {
            i += 1;
            continue;
        }
        let mut stmt = String::new();
        let mut j = i;
        while j < lines.len() && j < i + 20 {
            stmt.push_str(lines[j]);
            stmt.push('\n');
            let parsed = if is_import_start(trimmed) {
                parse_import_statement(&stmt)
            } else {
                parse_export_from_statement(&stmt)
            };
            if parsed.is_some() {
                if let Some(import) = parsed {
                    out.push(import);
                }
                break;
            }
            if lines[j].trim_end().ends_with(';') {
                break;
            }
            j += 1;
        }
        i = j + 1;
    }
    out
}

fn is_import_start(line: &str) -> bool {
    line.starts_with("import ")
        || line.starts_with("import{")
        || line.starts_with("import\"")
        || line.starts_with("import'")
        || line == "import"
}

fn is_export_from_start(line: &str) -> bool {
    line.starts_with("export ")
        && (line.contains(" from ") || line.contains(" from\"") || line.contains(" from'"))
}

fn parse_import_statement(stmt: &str) -> Option<ImportRef> {
    let mut rest = stmt.trim_start().strip_prefix("import")?;
    rest = rest.trim_start();
    if rest.is_empty() || rest.starts_with('(') {
        return None;
    }
    if let Some(after) = rest.strip_prefix('"') {
        return Some(ImportRef {
            specifier: take_quoted_body(after, '"'),
            named: Vec::new(),
            has_default: false,
            has_namespace: false,
            type_only: false,
        });
    }
    if let Some(after) = rest.strip_prefix('\'') {
        return Some(ImportRef {
            specifier: take_quoted_body(after, '\''),
            named: Vec::new(),
            has_default: false,
            has_namespace: false,
            type_only: false,
        });
    }
    let type_only = rest.starts_with("type ");
    if type_only {
        rest = rest["type ".len()..].trim_start();
    }
    let (head, specifier) = find_from_spec(rest)?;
    let head = head.trim();
    let named = named_imports(head);
    let has_namespace = head.contains('*') && head.contains(" as ");
    // `import Foo, { Bar }` / `import Foo from` / `import * as ns`
    let before_brace = head.split('{').next().unwrap_or(head).trim();
    let has_default = !has_namespace
        && !before_brace.is_empty()
        && before_brace.chars().next().is_some_and(is_ident_start);
    Some(ImportRef {
        specifier,
        named,
        has_default,
        has_namespace,
        type_only,
    })
}

fn parse_export_from_statement(stmt: &str) -> Option<ImportRef> {
    let rest = stmt.trim_start().strip_prefix("export")?;
    let mut rest = rest.trim_start();
    let type_only = rest.starts_with("type ");
    if type_only {
        rest = rest["type ".len()..].trim_start();
    }
    let (head, specifier) = find_from_spec(rest)?;
    let head = head.trim();
    let named = if head.starts_with('*') {
        Vec::new()
    } else if let Some(lo) = head.find('{') {
        let hi = head.rfind('}').unwrap_or(head.len());
        parse_name_list(&head[lo + 1..hi])
    } else {
        Vec::new()
    };
    Some(ImportRef {
        specifier,
        named,
        has_default: false,
        has_namespace: head.starts_with('*'),
        type_only,
    })
}

/// 去掉语句里的 `import` 前缀后,定位 `from` 后的模块说明符。
fn find_from_spec(rest: &str) -> Option<(&str, String)> {
    for (idx, _) in rest.match_indices("from") {
        let before = rest[..idx].chars().last();
        let after = rest[idx + 4..].trim_start();
        let quote = after.chars().next()?;
        if quote != '"' && quote != '\'' {
            continue;
        }
        // `from` 必须是独立 token(前一个字符是空白/逗号/`}`)或行首
        if before.is_some_and(|c| !c.is_whitespace() && c != ',' && c != '}') {
            continue;
        }
        let body = take_quoted_body(&after[1..], quote);
        if body.is_empty() {
            continue;
        }
        return Some((&rest[..idx], body));
    }
    None
}

fn named_imports(head: &str) -> Vec<String> {
    let Some(lo) = head.find('{') else {
        return Vec::new();
    };
    let Some(hi) = head.rfind('}') else {
        return Vec::new();
    };
    if lo >= hi {
        return Vec::new();
    }
    parse_name_list(&head[lo + 1..hi])
}

fn parse_name_list(list: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in split_top_level(list, ',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let part = part.strip_prefix("type ").unwrap_or(part).trim();
        // `a as b` 取对外名 b;`a` 原样
        let name = part.split_whitespace().last().unwrap_or(part);
        if !name.is_empty() {
            out.push(name.to_string());
        }
    }
    out
}

pub(super) fn export_names_of_line(line: &str) -> Vec<String> {
    let Some(rest) = line.strip_prefix("export ") else {
        return Vec::new();
    };
    let mut rest = rest.trim_start();
    if let Some(after) = rest.strip_prefix("type ") {
        rest = after.trim_start();
    }
    if rest.starts_with('*') {
        return vec!["*".to_string()];
    }
    if let Some(after) = rest.strip_prefix("default") {
        if after.is_empty() || after.chars().next().is_some_and(|c| !is_ident_char(c)) {
            return vec!["default".to_string()];
        }
    }
    let after_async = rest.strip_prefix("async ").unwrap_or(rest);
    for kw in [
        "function ",
        "const ",
        "let ",
        "var ",
        "class ",
        "interface ",
        "enum ",
    ] {
        if let Some(after) = after_async.strip_prefix(kw) {
            if matches!(kw, "const " | "let " | "var ") {
                return declarator_names(after);
            }
            let name = take_ident(after);
            return if name.is_empty() {
                Vec::new()
            } else {
                vec![name]
            };
        }
    }
    if let Some(after) = rest.strip_prefix('{') {
        if let Some(end) = after.find('}') {
            return parse_name_list(&after[..end]);
        }
    }
    Vec::new()
}

/// `export const a = 1, b = 2` / `export const { a, b } = obj` 的声明名。
fn declarator_names(after: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in split_top_level(after, ',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if part.starts_with('{') || part.starts_with('[') {
            let close = if part.starts_with('{') { '}' } else { ']' };
            if let Some(end) = part.find(close) {
                for name in split_top_level(&part[1..end], ',') {
                    let name = name.trim();
                    let name = name.split_whitespace().last().unwrap_or(name);
                    let name = name.trim_start_matches("...").trim();
                    if !name.is_empty() && is_ident_start(name.chars().next().unwrap_or(' ')) {
                        out.push(name.to_string());
                    }
                }
            }
            continue;
        }
        let name = take_ident(part);
        if !name.is_empty() {
            out.push(name);
        }
    }
    out
}

/// 按顶层分隔符切分(忽略括号/方括号/花括号与字符串内的分隔符)。
fn split_top_level(input: &str, sep: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in input.chars() {
        if let Some(q) = quote {
            buf.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' | '`' => {
                quote = Some(c);
                buf.push(c);
            }
            '(' | '[' | '{' => {
                depth += 1;
                buf.push(c);
            }
            ')' | ']' | '}' => {
                depth = (depth - 1).max(0);
                buf.push(c);
            }
            _ if c == sep && depth == 0 => {
                out.push(buf.trim().to_string());
                buf.clear();
            }
            _ => buf.push(c),
        }
    }
    if !buf.trim().is_empty() {
        out.push(buf.trim().to_string());
    }
    out
}

pub(super) fn take_ident(input: &str) -> String {
    input
        .chars()
        .take_while(|c| is_ident_char(*c))
        .collect::<String>()
}

fn is_ident_start(c: char) -> bool {
    c == '_' || c == '$' || c.is_alphabetic()
}

fn is_ident_char(c: char) -> bool {
    c == '_' || c == '$' || c.is_alphanumeric()
}

/// 去掉 JS 注释,保留换行(避免把注释里的示例 import 误判为真实引用)。
pub(crate) fn strip_js_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' | '`' => {
                quote = Some(c);
                out.push(c);
            }
            '/' if chars.peek() == Some(&'/') => {
                chars.next();
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut prev = '\0';
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                    }
                    if prev == '*' && n == '/' {
                        break;
                    }
                    prev = n;
                }
            }
            _ => out.push(c),
        }
    }
    out
}
