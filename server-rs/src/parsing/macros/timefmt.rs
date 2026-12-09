// Moment.js 日期格式转换器与时间差人性化工具(供 {{datetimeformat::fmt}} / {{timeDiff::a::b}} / {{idleDuration}})。
use chrono::{
    DateTime, Datelike, FixedOffset, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc,
};

/// 检测格式串在 `[...]` 字面量括号之外是否已包含 chrono `%` 占位符。
fn has_chrono_percent_outside_brackets(fmt: &str) -> bool {
    let mut in_bracket = false;
    for ch in fmt.chars() {
        match ch {
            '[' if !in_bracket => in_bracket = true,
            ']' if in_bracket => in_bracket = false,
            '%' if !in_bracket => return true,
            _ => {}
        }
    }
    false
}

/// 将 Moment.js 格式串转换为 chrono strftime 格式串:
/// - 若格式串在 `[...]` 外已含 `%`,按 chrono 原样直通(向后兼容);
/// - `[literal]` 括号内内容原样输出(内部 `%` 转义为 `%%`);
/// - 支持 `YYYY`/`YY`/`MMMM`/`MMM`/`MM`/`M`/`DD`/`D`/`dddd`/`ddd`/`dd`/`HH`/`H`/`hh`/`h`/
///   `mm`/`m`/`ss`/`s`/`SSS`/`A`/`a`/`ZZ`/`Z`/`LLLL`/`LLL`/`LL`/`LTS`/`LT`/`L`/`X`/`x`。
pub fn moment_to_chrono(fmt: &str) -> String {
    if has_chrono_percent_outside_brackets(fmt) {
        return fmt.to_string();
    }
    const TOKENS: &[(&str, &str)] = &[
        ("YYYY", "%Y"),
        ("MMMM", "%B"),
        ("dddd", "%A"),
        ("LLLL", "%A, %B %-d, %Y %-I:%M %p"),
        ("LLL", "%B %-d, %Y %-I:%M %p"),
        ("LTS", "%-I:%M:%S %p"),
        ("MMM", "%b"),
        ("ddd", "%a"),
        ("SSS", "%3f"),
        ("YY", "%y"),
        ("MM", "%m"),
        ("DD", "%d"),
        ("HH", "%H"),
        ("hh", "%I"),
        ("mm", "%M"),
        ("ss", "%S"),
        ("ZZ", "%z"),
        ("LL", "%B %-d, %Y"),
        ("LT", "%-I:%M %p"),
        ("M", "%-m"),
        ("D", "%-d"),
        ("H", "%-H"),
        ("h", "%-I"),
        ("m", "%-M"),
        ("s", "%-S"),
        ("A", "%p"),
        ("a", "%P"),
        ("Z", "%:z"),
        ("L", "%m/%d/%Y"),
        ("X", "%s"),
    ];
    let mut out = String::with_capacity(fmt.len() + 16);
    let bytes = fmt.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(rel_end) = fmt[i + 1..].find(']') {
                let literal = &fmt[i + 1..i + 1 + rel_end];
                out.push_str(&literal.replace('%', "%%"));
                i = i + 1 + rel_end + 1;
                continue;
            }
        }
        let rest = &fmt[i..];
        let mut matched = false;
        for &(tok, rep) in TOKENS {
            if rest.starts_with(tok) {
                out.push_str(rep);
                i += tok.len();
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        let ch = rest.chars().next().expect("i 在界内");
        if ch == '%' {
            out.push_str("%%");
        } else {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    out
}

/// 用指定时间对象按 Moment.js 或 chrono 格式串格式化(纯函数,便于单元测试)。
pub fn format_datetime_with<Tz: TimeZone>(dt: &DateTime<Tz>, fmt: &str) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let chrono_fmt = moment_to_chrono(fmt);
    // 防御性:chrono 0.4 在遇到未识别格式符时 .to_string() 可能 panic;先尝试 write!
    use std::fmt::Write;
    let mut buf = String::new();
    if write!(&mut buf, "{}", dt.format(&chrono_fmt)).is_ok() {
        buf
    } else {
        fmt.to_string()
    }
}

/// 格式化当前本地时间(`{{datetimeformat::fmt}}`)。
pub fn format_datetime_moment_or_chrono(fmt: &str) -> String {
    let now = Local::now();
    format_datetime_with(&now, fmt)
}

/// 解析常见时间字符串为 Unix 秒数(支持 RFC3339 / ISO 8601 / `YYYY-MM-DD HH:MM:SS` / `YYYY-MM-DD` / Unix 时间戳 / `HH:MM:SS`)。
pub fn parse_flexible_timestamp(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return Some(dt.timestamp());
    }
    if let Ok(dt) = DateTime::parse_from_rfc2822(s) {
        return Some(dt.timestamp());
    }
    // 兼容常见无时区日期时间格式
    for pat in [
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M",
        "%Y-%m-%dT%H:%M",
        "%Y/%m/%d %H:%M:%S",
        "%Y/%m/%d %H:%M",
        "%B %d, %Y %I:%M %p",
        "%b %d, %Y %I:%M %p",
    ] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(s, pat) {
            return Some(ndt.and_utc().timestamp());
        }
    }
    for pat in ["%Y-%m-%d", "%Y/%m/%d"] {
        if let Ok(nd) = NaiveDate::parse_from_str(s, pat) {
            if let Some(ndt) = nd.and_hms_opt(0, 0, 0) {
                return Some(ndt.and_utc().timestamp());
            }
        }
    }
    for pat in ["%H:%M:%S", "%H:%M"] {
        if let Ok(nt) = NaiveTime::parse_from_str(s, pat) {
            let today = Utc::now().date_naive();
            return Some(NaiveDateTime::new(today, nt).and_utc().timestamp());
        }
    }
    // 纯数字:>= 1e11 视作毫秒时间戳,否则视作秒时间戳
    if let Ok(n) = s.parse::<i64>() {
        return Some(if n.abs() >= 100_000_000_000 {
            n / 1000
        } else {
            n
        });
    }
    // 兼容 YYYY-MM-DD HH:MM:SS +08:00 等带偏移量写法
    if let Ok(dt) = DateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S %z") {
        return Some(dt.timestamp());
    }
    let _ = (FixedOffset::east_opt(0), Utc::now().year());
    None
}

/// Moment.js 风格持续时间人性化(`humanize` / `humanize(true)`):
/// - `with_suffix == false`: `"a few seconds"`, `"a minute"`, `"5 minutes"`, `"an hour"`, `"3 hours"`, `"a day"`, `"2 days"`, ...
/// - `with_suffix == true`: 负值 `"3 hours ago"`, 正值 `"in 3 hours"`。
pub fn humanize_duration_secs(diff_secs: i64, with_suffix: bool) -> String {
    let abs = diff_secs.unsigned_abs();
    let unit = if abs < 45 {
        "a few seconds".to_string()
    } else if abs < 90 {
        "a minute".to_string()
    } else if abs < 45 * 60 {
        format!("{} minutes", (abs + 30) / 60)
    } else if abs < 90 * 60 {
        "an hour".to_string()
    } else if abs < 22 * 3600 {
        format!("{} hours", (abs + 1800) / 3600)
    } else if abs < 36 * 3600 {
        "a day".to_string()
    } else if abs < 26 * 86400 {
        format!("{} days", (abs + 43200) / 86400)
    } else if abs < 45 * 86400 {
        "a month".to_string()
    } else if abs < 320 * 86400 {
        format!("{} months", (abs + 15 * 86400) / (30 * 86400))
    } else if abs < 548 * 86400 {
        "a year".to_string()
    } else {
        format!("{} years", (abs + 182 * 86400) / (365 * 86400))
    };
    if !with_suffix {
        return unit;
    }
    if diff_secs < 0 {
        format!("{unit} ago")
    } else if diff_secs > 0 {
        format!("in {unit}")
    } else {
        "a few seconds ago".to_string()
    }
}

/// 计算两个时间字符串的人性化时间差(`{{timeDiff::left::right}}`,对齐 ST `time-macros.js:114-117`)。
pub fn eval_time_diff(left: &str, right: &str) -> String {
    let (Some(l), Some(r)) = (
        parse_flexible_timestamp(left),
        parse_flexible_timestamp(right),
    ) else {
        return String::new();
    };
    humanize_duration_secs(l - r, true)
}
