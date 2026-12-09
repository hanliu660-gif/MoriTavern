// parser_ext.rs — EJS 语法扩展解析(switch/case/default、对象/数组解构声明)。
// 独立成兄弟模块,保持 parser.rs 严格低于 1,000 行阈值。
use super::ast::*;
use super::lexer::*;
use super::parser::Parser;

impl<'a> Parser<'a> {
    /// 解析属性访问名（允许标识符与任意 JS 关键字，如 `set.delete()` / `map.delete()` / `obj.default`）
    pub(super) fn expect_prop_name(&mut self, ctx: &str) -> Result<String, String> {
        match self.next() {
            Tok::Ident(s) => Ok(s),
            Tok::Kw(kw) => Ok(match kw {
                Kw::If => "if",
                Kw::Else => "else",
                Kw::For => "for",
                Kw::In => "in",
                Kw::Of => "of",
                Kw::Var => "var",
                Kw::Let => "let",
                Kw::Const => "const",
                Kw::Function => "function",
                Kw::Return => "return",
                Kw::Break => "break",
                Kw::Continue => "continue",
                Kw::While => "while",
                Kw::True => "true",
                Kw::False => "false",
                Kw::Null => "null",
                Kw::Undefined => "undefined",
                Kw::Typeof => "typeof",
                Kw::Try => "try",
                Kw::Catch => "catch",
                Kw::Finally => "finally",
                Kw::Throw => "throw",
                Kw::Await => "await",
                Kw::Delete => "delete",
                Kw::New => "new",
                Kw::Switch => "switch",
                Kw::Case => "case",
                Kw::Default => "default",
            }
            .to_string()),
            other => Err(format!("{ctx}: 期望属性名,实际 {other:?}")),
        }
    }

    /// 解析 `switch (discriminant) { case expr: ... default: ... }`
    pub(super) fn parse_switch_stmt(&mut self) -> Result<Stmt, String> {
        self.next(); // consume `switch`
        self.expect_p(P::LParen, "switch")?;
        let discriminant = self.parse_expr()?;
        self.expect_p(P::RParen, "switch")?;
        self.expect_p(P::LBrace, "switch")?;
        let mut cases: Vec<(Option<Expr>, Vec<Stmt>)> = Vec::new();
        loop {
            match self.peek() {
                Tok::P(P::RBrace) | Tok::Eof => break,
                Tok::Kw(Kw::Case) => {
                    self.next();
                    let test = self.parse_expr()?;
                    self.expect_p(P::Colon, "case")?;
                    let body = self.parse_switch_case_body()?;
                    cases.push((Some(test), body));
                }
                Tok::Kw(Kw::Default) => {
                    self.next();
                    self.expect_p(P::Colon, "default")?;
                    let body = self.parse_switch_case_body()?;
                    cases.push((None, body));
                }
                other => return Err(format!("switch 中期望 case 或 default,实际 {other:?}")),
            }
        }
        self.expect_p(P::RBrace, "switch")?;
        Ok(Stmt::Switch {
            discriminant,
            cases,
        })
    }

    fn parse_switch_case_body(&mut self) -> Result<Vec<Stmt>, String> {
        let mut body = Vec::new();
        while !matches!(
            self.peek(),
            Tok::Kw(Kw::Case) | Tok::Kw(Kw::Default) | Tok::P(P::RBrace) | Tok::Eof
        ) {
            body.push(self.parse_stmt()?);
        }
        Ok(body)
    }

    /// 解析 `var/let/const` 单个绑定模式:标识符、`{ a, b: alias, c = def }`、`[x, , y = def]`
    pub(super) fn parse_var_pattern(&mut self) -> Result<VarPattern, String> {
        match self.peek() {
            Tok::P(P::LBrace) => {
                self.next();
                let mut fields = Vec::new();
                loop {
                    if matches!(self.peek(), Tok::P(P::RBrace)) {
                        break;
                    }
                    let key = match self.next() {
                        Tok::Ident(s) | Tok::Str(s) => s,
                        other => return Err(format!("对象解构期望属性名,实际 {other:?}")),
                    };
                    let alias = if matches!(self.peek(), Tok::P(P::Colon)) {
                        self.next();
                        self.expect_ident("对象解构别名")?
                    } else {
                        key.clone()
                    };
                    let default = if matches!(self.peek(), Tok::P(P::Assign)) {
                        self.next();
                        Some(self.parse_assign()?)
                    } else {
                        None
                    };
                    fields.push((key, alias, default));
                    if matches!(self.peek(), Tok::P(P::Comma)) {
                        self.next();
                    } else {
                        break;
                    }
                }
                self.expect_p(P::RBrace, "对象解构")?;
                Ok(VarPattern::Object(fields))
            }
            Tok::P(P::LBracket) => {
                self.next();
                let mut items = Vec::new();
                loop {
                    if matches!(self.peek(), Tok::P(P::RBracket)) {
                        break;
                    }
                    if matches!(self.peek(), Tok::P(P::Comma)) {
                        self.next();
                        items.push((None, None));
                        continue;
                    }
                    let name = self.expect_ident("数组解构元素")?;
                    let default = if matches!(self.peek(), Tok::P(P::Assign)) {
                        self.next();
                        Some(self.parse_assign()?)
                    } else {
                        None
                    };
                    items.push((Some(name), default));
                    if matches!(self.peek(), Tok::P(P::Comma)) {
                        self.next();
                    } else {
                        break;
                    }
                }
                self.expect_p(P::RBracket, "数组解构")?;
                Ok(VarPattern::Array(items))
            }
            _ => Ok(VarPattern::Ident(self.expect_ident("变量声明")?)),
        }
    }
}
