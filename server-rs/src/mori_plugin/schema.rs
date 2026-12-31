use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use std::fmt;

// 使用 serde 的标准深度限制，同时拒绝重复键。不能让不同解析器对清单或请求产生不同理解。
struct Unique(Value);
struct UniqueVisitor;
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        d.deserialize_any(UniqueVisitor)
    }
}
impl<'de> Visitor<'de> for UniqueVisitor {
    type Value = Unique;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("一个 JSON 值")
    }
    fn visit_unit<E>(self) -> std::result::Result<Unique, E> {
        Ok(Unique(Value::Null))
    }
    fn visit_bool<E>(self, v: bool) -> std::result::Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_u64<E>(self, v: u64) -> std::result::Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_i64<E>(self, v: i64) -> std::result::Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_f64<E: Error>(self, v: f64) -> std::result::Result<Unique, E> {
        serde_json::Number::from_f64(v)
            .map(|n| Unique(n.into()))
            .ok_or_else(|| E::custom("数字无效"))
    }
    fn visit_str<E>(self, v: &str) -> std::result::Result<Unique, E> {
        Ok(Unique(v.into()))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Unique, A::Error> {
        let mut values = Vec::new();
        while let Some(Unique(value)) = seq.next_element()? {
            if values.len() >= 8192 {
                return Err(A::Error::custom("数组过长"));
            }
            values.push(value);
        }
        Ok(Unique(values.into()))
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<Unique, M::Error> {
        let mut values = serde_json::Map::new();
        while let Some(key) = map.next_key::<String>()? {
            if values.len() >= 8192 || values.contains_key(&key) {
                return Err(M::Error::custom("重复键或字段过多"));
            }
            values.insert(key, map.next_value::<Unique>()?.0);
        }
        Ok(Unique(values.into()))
    }
}

pub(super) fn parse_unique(bytes: &[u8]) -> serde_json::Result<Value> {
    serde_json::from_slice::<Unique>(bytes).map(|unique| unique.0)
}
pub(super) fn encode(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}
pub(super) fn decode(v: &Value, max: usize) -> Result<Vec<u8>> {
    let s = v.as_str().ok_or_else(|| bad("需要标准 base64 字符串。"))?;
    if s.len() > max.div_ceil(3) * 4 {
        return Err(quota("文件超过大小上限。"));
    }
    let data = STANDARD
        .decode(s)
        .map_err(|_| bad("文件的 base64 内容无效。"))?;
    if data.len() > max {
        return Err(quota("文件超过大小上限。"));
    }
    Ok(data)
}
pub(super) fn fields(v: &Value, must: &[&str], maybe: &[&str]) -> Result<()> {
    let map = v.as_object().ok_or_else(|| bad("需要 JSON 对象。"))?;
    for key in must {
        if !map.contains_key(*key) {
            return Err(bad(format!("缺少必要字段 {key}。")));
        }
    }
    require(
        map.keys()
            .all(|k| must.contains(&k.as_str()) || maybe.contains(&k.as_str())),
        "含未定义或冲突的字段，请检查字段名称和层级。",
    )
}
pub(super) fn object(v: &Value) -> Result<&serde_json::Map<String, Value>> {
    v.as_object().ok_or_else(|| bad("需要 JSON 对象。"))
}
pub(super) fn list(v: &Value, limit: usize) -> Result<&[Value]> {
    let values = v.as_array().ok_or_else(|| bad("需要 JSON 数组。"))?;
    if values.len() > limit {
        return Err(bad(format!("数组最多允许 {limit} 项。")));
    }
    Ok(values)
}
pub(super) fn json_size(v: &Value, limit: usize) -> Result<()> {
    if serde_json::to_vec(v)
        .map_err(|_| bad("无法序列化 JSON。"))?
        .len()
        > limit
    {
        return Err(quota("插件数据超过字节上限。"));
    }
    Ok(())
}
pub(super) fn boolean(v: &Value) -> Result<bool> {
    v.as_bool().ok_or_else(|| bad("需要布尔值。"))
}
pub(super) fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| bad("数值无效。"))
}
pub(super) fn text(v: &Value, n: usize) -> Result<&str> {
    v.as_str()
        .filter(|s| s.chars().count() <= n && !s.contains('\0'))
        .ok_or_else(|| bad(format!("文本无效或超过 {n} 字。")))
}
pub(super) fn label(v: &Value, n: usize) -> Result<&str> {
    let v = text(v, n)?;
    require(
        !v.trim().is_empty() && !v.chars().any(char::is_control),
        "名称、标题或标识不能为空或含控制字符。",
    )?;
    Ok(v)
}
pub(super) fn reserved(key: &str) -> bool {
    matches!(key, "__proto__" | "prototype" | "constructor")
}
pub(super) fn key(s: &str) -> Result<&str> {
    let b = s.as_bytes();
    require(
        b.len() <= 64
            && b.first().is_some_and(u8::is_ascii_alphabetic)
            && b.iter()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(c))
            && !reserved(s),
        "标识需由英文开头，限 64 位英文、数字、点、下划线和横线，且不能为保留名。",
    )?;
    Ok(s)
}
pub(super) fn unique_strings(v: &Value, max: usize) -> Result<Vec<&str>> {
    let mut found = Vec::new();
    for item in list(v, max)? {
        let s = item.as_str().ok_or_else(|| bad("列表项必须是字符串。"))?;
        require(!found.contains(&s), "列表有重复项。")?;
        found.push(s);
    }
    Ok(found)
}
pub(super) fn member(v: &Value, choices: &[&str]) -> Result<()> {
    require(
        v.as_str().is_some_and(|s| choices.contains(&s)),
        "字段值不在允许范围内。",
    )
}
pub(super) fn capability(mf: &Value, cap: &str) -> bool {
    mf["permissions"]
        .as_array()
        .is_some_and(|a| a.iter().any(|x| x == cap))
}
pub(super) fn needed(mf: &Value, cap: &str) -> Result<()> {
    if capability(mf, cap) {
        Ok(())
    } else {
        Err(forbid(&format!("插件未获准使用 {cap} 能力。")))
    }
}
