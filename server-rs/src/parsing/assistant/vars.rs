// 酒馆助手变量树(stat_data)维护(L1 老层 · parsing/assistant):
// AssistantVars 结构体 + 点路径工具(split_path/path_get/path_set/set_at/remove_path/value_to_f64)
// 与 YAML 风格格式化(format_value/format_scalar)。
// 与前端 web/src/mvu/ 的约定保持一致:变量树根即 stat_data,点路径访问。
use serde_json::{json, Map, Value};

use super::ejs;
use super::json5_repair::parse_json_tolerant;
use super::patch::PatchOp;
pub use super::vars_path::{
    compute_delta_data, escape_json_pointer_segment, format_json_pointer, split_path,
    unescape_json_pointer_segment,
};
use super::vars_path::json_values_equal;

// ===================== 变量树 =====================

/// 会话级酒馆助手变量树(根即 stat_data)
#[derive(Debug, Clone)]
pub struct AssistantVars {
    /// 变量树根;pub(super) 供同模块子文件(initvar 构造)访问,crate 外仅经 tree() 方法读取
    pub(super) tree: Value,
}

impl Default for AssistantVars {
    fn default() -> Self {
        Self::new()
    }
}

impl AssistantVars {
    pub fn new() -> Self {
        AssistantVars { tree: json!({}) }
    }

    pub fn from_value(v: Value) -> Self {
        AssistantVars { tree: v }
    }

    /// 从持久化 JSON 加载;解析失败返回空树
    pub fn from_json(s: &str) -> Self {
        serde_json::from_str(s)
            .map(Self::from_value)
            .unwrap_or_else(|_| Self::new())
    }

    pub fn tree(&self) -> &Value {
        &self.tree
    }

    pub fn is_empty(&self) -> bool {
        self.tree.as_object().map(|m| m.is_empty()).unwrap_or(true)
    }

    pub fn to_json(&self) -> String {
        self.tree.to_string()
    }

    /// 按点路径取树中值(不存在返回 None)
    pub fn get_value(&self, path: &str) -> Option<&Value> {
        let segs = split_path(path);
        if segs.is_empty() {
            return Some(&self.tree);
        }
        path_get(&self.tree, &segs)
    }

    /// 按点路径写值(自动创建中间对象/数组)
    pub fn set(&mut self, path: &str, v: Value) {
        let segs = split_path(path);
        path_set(&mut self.tree, &segs, v);
    }

    /// 按点路径删除键;存在且删除返回 true
    pub fn remove(&mut self, path: &str) -> bool {
        let segs = split_path(path);
        if segs.is_empty() || path_get(&self.tree, &segs).is_none() {
            return false;
        }
        remove_path(&mut self.tree, &segs);
        true
    }

    /// 数值加 delta;目标非数字返回 Err;路径不存在按 0 起步创建
    pub fn add(&mut self, path: &str, delta: f64) -> Result<(), String> {
        let segs = split_path(path);
        let n = match path_get(&self.tree, &segs) {
            Some(cur) => value_to_f64(cur).ok_or_else(|| format!("变量不是数字: {path}"))?,
            None => 0.0,
        };
        path_set(&mut self.tree, &segs, json!(n + delta));
        Ok(())
    }

    /// EJS 解释器用:取值为 JsValue(undefined 表示不存在)
    pub(crate) fn get_js(&self, path: &str) -> ejs::JsValue {
        match self.get_value(path) {
            Some(v) => ejs::value_to_js(v),
            None => ejs::JsValue::Undefined,
        }
    }

    /// EJS 解释器用:写值
    pub(crate) fn set_js(&mut self, path: &str, v: ejs::JsValue) {
        self.set(path, ejs::js_to_json(&v));
    }

    /// EJS 解释器用:数值加(失败静默,保持原值)
    pub(crate) fn add_js(&mut self, path: &str, delta: f64) {
        let _ = self.add(path, delta);
    }

    /// 格式化输出({{format_message_variable}} / <StatusPlaceHolderImpl/>):
    /// YAML 风格缩进,字符串带双引号,数字/布尔裸输出。
    pub fn format(&self, path: Option<&str>) -> String {
        let v = match path {
            Some(p) => self.get_value(p).unwrap_or(&Value::Null),
            None => &self.tree,
        };
        let mut out = String::new();
        format_value(v, 0, &mut out);
        out
    }

    /// 应用 JSON Patch 操作序列(原子快照回滚:任一致命失败回滚到调用前状态)。
    /// 同时内置两项社区容错防线：
    /// 1) 根变量树防毁坏守卫：拒绝用非对象覆写根 `stat_data`；
    /// 2) 容器类型自动纠错：当已有槽位是 Array/Object 而模型把值序列化为 JSON 字符串
    ///    （如 GLM 常见 `"[\"长剑\",\"药水\"]"` 触发 Zod expected array）时自动二次解析还原。
    pub fn apply_patches(&mut self, ops: &[PatchOp]) -> Result<(), String> {
        let snapshot = self.tree.clone();
        for op in ops {
            if let Err(e) = self.apply_single_op(op) {
                self.tree = snapshot;
                return Err(e);
            }
        }
        Ok(())
    }

    /// 宽容逐条应用补丁（面向 LLM 正文自动更新）：单条失败（如对非数字做 delta 或非法根覆写）
    /// 仅回滚该条并记录警告，不拖垮同楼其余合法补丁；若 RFC 6902 `test` 断言失败则立即中止后续补丁。
    /// 返回 `(成功条数, 警告清单)`。
    pub fn apply_patches_lenient(&mut self, ops: &[PatchOp]) -> (usize, Vec<String>) {
        let mut applied = 0usize;
        let mut warnings = Vec::new();
        for op in ops {
            let snap = self.tree.clone();
            match self.apply_single_op(op) {
                Ok(()) => applied += 1,
                Err(e) => {
                    self.tree = snap;
                    warnings.push(e);
                    if matches!(op, PatchOp::Test { .. }) {
                        break;
                    }
                }
            }
        }
        (applied, warnings)
    }

    fn apply_single_op(&mut self, op: &PatchOp) -> Result<(), String> {
        match op {
            PatchOp::Replace { path, value, .. } => {
                let segs = split_path(path);
                if segs.is_empty() && !value.is_object() {
                    return Err("禁止用非对象覆写根变量树".to_string());
                }
                let coerced = coerce_value_for_slot(path_get(&self.tree, &segs), value.clone());
                path_set(&mut self.tree, &segs, coerced);
                Ok(())
            }
            PatchOp::Insert { path, value, .. } => {
                let segs = split_path(path);
                if segs.is_empty() {
                    if !value.is_object() {
                        return Err("禁止用非对象覆写根变量树".to_string());
                    }
                    self.tree = value.clone();
                    return Ok(());
                }
                path_insert(&mut self.tree, &segs, value.clone(), path)
            }
            PatchOp::Assign {
                path,
                key_or_index,
                value,
                ..
            } => apply_assign(&mut self.tree, path, key_or_index.as_ref(), value.clone()),
            PatchOp::Delta { path, value, .. } => {
                self.add(path, *value).map_err(|e| format!("delta 失败({path}): {e}"))
            }
            PatchOp::Remove { path, .. } => {
                let segs = split_path(path);
                remove_path(&mut self.tree, &segs);
                Ok(())
            }
            PatchOp::RemoveItem { path, target, .. } => {
                apply_remove_item(&mut self.tree, path, target);
                Ok(())
            }
            PatchOp::Move { from, to, .. } => {
                let segs = split_path(from);
                // 与前端一致:源缺失时整条跳过(容错优先,不整批失败)
                let Some(v) = path_get(&self.tree, &segs).cloned() else {
                    return Ok(());
                };
                let to_segs = split_path(to);
                if to_segs.is_empty() && !v.is_object() {
                    return Err("禁止将非对象移动为根变量树".to_string());
                }
                path_set(&mut self.tree, &to_segs, v);
                remove_path(&mut self.tree, &segs);
                Ok(())
            }
            PatchOp::Copy { from, to, .. } => {
                let from_segs = split_path(from);
                let Some(v) = path_get(&self.tree, &from_segs).cloned() else {
                    return Err(format!("copy 源路径不存在: {from}"));
                };
                let to_segs = split_path(to);
                if to_segs.is_empty() {
                    if !v.is_object() {
                        return Err("禁止将非对象复制为根变量树".to_string());
                    }
                    self.tree = v;
                    return Ok(());
                }
                path_insert(&mut self.tree, &to_segs, v, to)
            }
            PatchOp::Test { path, value, .. } => {
                let segs = split_path(path);
                match path_get(&self.tree, &segs) {
                    Some(actual) if json_values_equal(actual, value) => Ok(()),
                    Some(actual) => Err(format!(
                        "test 断言失败({path}): 期望 {value}, 实际 {actual}"
                    )),
                    None => Err(format!("test 断言失败({path}): 路径不存在")),
                }
            }
        }
    }
}

/// 当既有槽位已是数组/对象、而模型误把新值写成带引号的 JSON 字符串时（如 `"[\"a\",\"b\"]"`），
/// 自动还原为对应 Array / Object，防止 MVU-Zod 校验报 `expected array, received string`。
fn coerce_value_for_slot(existing: Option<&Value>, incoming: Value) -> Value {
    let Value::String(ref raw) = incoming else {
        return incoming;
    };
    let trimmed = raw.trim();
    match existing {
        Some(Value::Array(_)) if trimmed.starts_with('[') && trimmed.ends_with(']') => {
            if let Ok(Value::Array(arr)) = parse_json_tolerant(trimmed) {
                return Value::Array(arr);
            }
        }
        Some(Value::Object(_)) if trimmed.starts_with('{') && trimmed.ends_with('}') => {
            if let Ok(Value::Object(obj)) = parse_json_tolerant(trimmed) {
                return Value::Object(obj);
            }
        }
        _ => {}
    }
    incoming
}

// ===================== 路径读写工具 =====================

pub fn path_get<'a>(mut cur: &'a Value, segs: &[String]) -> Option<&'a Value> {
    for s in segs {
        match cur {
            Value::Object(m) => cur = m.get(s)?,
            Value::Array(a) => {
                let idx: usize = s.parse().ok()?;
                cur = a.get(idx)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

/// 按路径写值;中间标量自动替换为对象/数组(与前端 pathSet 语义一致)
pub fn path_set(root: &mut Value, segs: &[String], v: Value) {
    if segs.is_empty() {
        *root = v;
        return;
    }
    let mut cur = root;
    let mut idx = 0usize;
    while idx < segs.len() {
        let s = &segs[idx];
        let last = idx == segs.len() - 1;
        if last {
            set_at(cur, s, v);
            return;
        }
        let next_is_idx = segs[idx + 1].parse::<usize>().is_ok() || segs[idx + 1] == "-";
        if cur.is_object() {
            // 上方 is_object() 判定保证为对象,as_object_mut 必然成功
            let m = cur.as_object_mut().expect("已判定为对象,必然可取可变引用");
            if !m.contains_key(s) {
                m.insert(s.clone(), if next_is_idx { json!([]) } else { json!({}) });
            }
            // 键缺失时上方已 insert,必然存在
            cur = m.get_mut(s).expect("键刚确认存在,必然可取");
            idx += 1;
        } else if cur.is_array() {
            let idx_num: usize = s.parse().unwrap_or(0);
            // 上方 is_array() 判定保证为数组,as_array_mut 必然成功
            let a = cur.as_array_mut().expect("已判定为数组,必然可取可变引用");
            while a.len() <= idx_num {
                a.push(Value::Null);
            }
            cur = &mut a[idx_num];
            idx += 1;
        } else {
            // 标量被中间路径穿越:替换为容器后重试本段
            *cur = if next_is_idx { json!([]) } else { json!({}) };
        }
    }
}

fn set_at(cur: &mut Value, key: &str, v: Value) {
    if key == "-" {
        // 数组追加
        if let Value::Array(a) = cur {
            a.push(v);
        } else {
            *cur = json!([v]);
        }
        return;
    }
    if let Value::Array(a) = cur {
        let idx: usize = key.parse().unwrap_or(0);
        while a.len() <= idx {
            a.push(Value::Null);
        }
        a[idx] = v;
        return;
    }
    if let Value::Object(m) = cur {
        m.insert(key.to_string(), v);
        return;
    }
    let mut m = Map::new();
    m.insert(key.to_string(), v);
    *cur = Value::Object(m);
}

/// RFC 6902 Insert:数组界内数字索引做 splice(元素右移),`"-"` 或越界索引追加;对象赋值属性键。
fn path_insert(root: &mut Value, segs: &[String], v: Value, raw_path: &str) -> Result<(), String> {
    let mut cur = root;
    let mut idx = 0usize;
    while idx < segs.len() - 1 {
        let s = &segs[idx];
        let next_is_idx = segs[idx + 1].parse::<usize>().is_ok() || segs[idx + 1] == "-";
        if cur.is_object() {
            let m = cur.as_object_mut().expect("已判定为对象,必然可取可变引用");
            if !m.contains_key(s) {
                m.insert(s.clone(), if next_is_idx { json!([]) } else { json!({}) });
            }
            cur = m.get_mut(s).expect("键刚确认存在,必然可取");
            idx += 1;
        } else if cur.is_array() {
            let idx_num: usize = s.parse().unwrap_or(0);
            let a = cur.as_array_mut().expect("已判定为数组,必然可取可变引用");
            while a.len() <= idx_num {
                a.push(Value::Null);
            }
            cur = &mut a[idx_num];
            idx += 1;
        } else {
            *cur = if next_is_idx { json!([]) } else { json!({}) };
        }
    }
    let last = &segs[segs.len() - 1];
    match cur {
        Value::Array(arr) => {
            if last == "-" {
                arr.push(v);
            } else if let Ok(pos) = last.parse::<usize>() {
                if pos < arr.len() {
                    arr.insert(pos, v);
                } else {
                    arr.push(v);
                }
            } else {
                return Err(format!("数组插入索引非法({raw_path}): '{last}'"));
            }
            Ok(())
        }
        Value::Object(map) => {
            let coerced = coerce_value_for_slot(map.get(last), v);
            map.insert(last.clone(), coerced);
            Ok(())
        }
        other => {
            if last == "-" || last.parse::<usize>().is_ok() {
                *other = json!([v]);
            } else {
                let mut m = Map::new();
                m.insert(last.clone(), v);
                *other = Value::Object(m);
            }
            Ok(())
        }
    }
}

fn path_get_mut<'a>(mut cur: &'a mut Value, segs: &[String]) -> Option<&'a mut Value> {
    for s in segs {
        match cur {
            Value::Object(m) => cur = m.get_mut(s)?,
            Value::Array(a) => {
                let idx: usize = s.parse().ok()?;
                cur = a.get_mut(idx)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

fn deep_merge_object(target: &mut Map<String, Value>, incoming: Map<String, Value>) {
    for (k, v) in incoming {
        match (target.get_mut(&k), v) {
            (Some(Value::Object(dst)), Value::Object(src)) => deep_merge_object(dst, src),
            (_, val) => {
                target.insert(k, val);
            }
        }
    }
}

fn value_as_nonneg_int(v: &Value) -> Option<usize> {
    match v {
        Value::Number(n) => {
            if let Some(u) = n.as_u64() {
                usize::try_from(u).ok()
            } else if let Some(f) = n.as_f64() {
                if f.is_finite() && f >= 0.0 && f.fract() == 0.0 {
                    Some(f as usize)
                } else {
                    None
                }
            } else {
                None
            }
        }
        _ => None,
    }
}

fn key_value_to_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

/// MagVarUpdate `_.assign` / `_.insert` 执行(2 参或 3 参,绝不用标量覆写数组/对象)
fn apply_assign(
    root: &mut Value,
    path: &str,
    key_or_index: Option<&Value>,
    value: Value,
) -> Result<(), String> {
    let segs = split_path(path);
    match key_or_index {
        None => {
            if let Some(target) = path_get_mut(root, &segs) {
                match target {
                    Value::Array(arr) => {
                        arr.push(value);
                        Ok(())
                    }
                    Value::Object(map) => {
                        if let Value::Object(inc) = value {
                            deep_merge_object(map, inc);
                            Ok(())
                        } else {
                            Err(format!(
                                "assign/insert 拒绝用非对象覆写对象容器({path})"
                            ))
                        }
                    }
                    _ => Err(format!("assign/insert 目标不是数组或对象({path})")),
                }
            } else if segs.is_empty() {
                Err("禁止用非对象覆写根变量树".to_string())
            } else if value.is_object() {
                path_set(root, &segs, value);
                Ok(())
            } else {
                path_set(root, &segs, Value::Array(vec![value]));
                Ok(())
            }
        }
        Some(k) => {
            if let Some(target) = path_get_mut(root, &segs) {
                match target {
                    Value::Array(arr) => {
                        if k.as_str() == Some("-") {
                            arr.push(value);
                            Ok(())
                        } else if let Some(pos) = value_as_nonneg_int(k)
                            .or_else(|| k.as_str().and_then(|s| s.trim().parse::<usize>().ok()))
                        {
                            if pos < arr.len() {
                                arr.insert(pos, value);
                            } else {
                                arr.push(value);
                            }
                            Ok(())
                        } else {
                            Err(format!("assign/insert 数组索引非法({path}): {k}"))
                        }
                    }
                    Value::Object(map) => {
                        let key_str = key_value_to_string(k);
                        let coerced = coerce_value_for_slot(map.get(&key_str), value);
                        map.insert(key_str, coerced);
                        Ok(())
                    }
                    _ => Err(format!("assign/insert 目标不是数组或对象({path})")),
                }
            } else if segs.is_empty() {
                if let Some(map) = root.as_object_mut() {
                    map.insert(key_value_to_string(k), value);
                    Ok(())
                } else {
                    Err("根变量树不是对象".to_string())
                }
            } else if k.as_str() == Some("-") || value_as_nonneg_int(k).is_some() {
                path_set(root, &segs, Value::Array(vec![value]));
                Ok(())
            } else {
                let mut m = Map::new();
                m.insert(key_value_to_string(k), value);
                path_set(root, &segs, Value::Object(m));
                Ok(())
            }
        }
    }
}

/// MagVarUpdate 2/3 参 `_.remove` / `_.unset` / `_.delete`:绝不删除整个容器!
fn apply_remove_item(root: &mut Value, path: &str, target: &Value) {
    let segs = split_path(path);
    let Some(container) = path_get_mut(root, &segs) else {
        return;
    };
    match container {
        Value::Array(arr) => {
            if let Some(idx) = value_as_nonneg_int(target) {
                if idx < arr.len() {
                    arr.remove(idx);
                    return;
                }
            }
            if let Some(pos) = arr.iter().position(|item| json_values_equal(item, target)) {
                arr.remove(pos);
            }
        }
        Value::Object(map) => {
            if let Some(k) = target.as_str() {
                map.remove(k);
            } else if let Some(idx) = value_as_nonneg_int(target) {
                let num_key = idx.to_string();
                if map.contains_key(&num_key) {
                    map.remove(&num_key);
                } else if let Some(nth_key) = map.keys().nth(idx).cloned() {
                    map.remove(&nth_key);
                }
            } else {
                map.remove(&key_value_to_string(target));
            }
        }
        _ => {}
    }
}

fn remove_path(root: &mut Value, segs: &[String]) {
    if segs.is_empty() {
        return;
    }
    let mut cur = root;
    for s in &segs[..segs.len() - 1] {
        match cur {
            Value::Object(m) => match m.get_mut(s) {
                Some(v) => cur = v,
                None => return,
            },
            Value::Array(a) => {
                let idx: usize = s.parse().unwrap_or(0);
                match a.get_mut(idx) {
                    Some(v) => cur = v,
                    None => return,
                }
            }
            _ => return,
        }
    }
    let last = &segs[segs.len() - 1];
    match cur {
        Value::Object(m) => {
            m.remove(last);
        }
        Value::Array(a) => {
            if let Ok(idx) = last.parse::<usize>() {
                if idx < a.len() {
                    a.remove(idx);
                }
            }
        }
        _ => {}
    }
}

fn value_to_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::Null => Some(0.0),
        _ => None,
    }
}

// ===================== 格式化 =====================

fn format_value(v: &Value, indent: usize, out: &mut String) {
    let pad = "  ".repeat(indent);
    match v {
        Value::Object(m) => {
            for (k, val) in m {
                out.push_str(&pad);
                out.push_str(k);
                out.push_str(": ");
                match val {
                    Value::Object(_) | Value::Array(_) => {
                        out.push('\n');
                        format_value(val, indent + 1, out);
                    }
                    _ => {
                        out.push_str(&format_scalar(val));
                        out.push('\n');
                    }
                }
            }
        }
        Value::Array(a) => {
            for item in a {
                out.push_str(&pad);
                out.push_str("- ");
                match item {
                    Value::Object(_) | Value::Array(_) => {
                        out.push('\n');
                        format_value(item, indent + 1, out);
                    }
                    _ => {
                        out.push_str(&format_scalar(item));
                        out.push('\n');
                    }
                }
            }
        }
        _ => {
            out.push_str(&format_scalar(v));
            out.push('\n');
        }
    }
}

pub(super) fn format_scalar(v: &Value) -> String {
    match v {
        Value::String(s) => format!("\"{s}\""),
        Value::Number(n) => match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < 1e15 => format!("{}", f as i64),
            Some(f) => format!("{f}"),
            None => n.to_string(),
        },
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn coerces_stringified_array_and_object_for_existing_container_slots() {
        let mut vars = AssistantVars::from_value(json!({
            "背包": ["木剑"],
            "装备": { "武器": "木剑" },
            "备注": "普通文字"
        }));
        let ops = vec![
            PatchOp::Replace {
                path: "/背包".into(),
                value: json!(r#"["木剑", "红药水"]"#),
                reason: None,
            },
            PatchOp::Replace {
                path: "/装备".into(),
                value: json!(r#"{ "武器": "铁剑", "防具": "皮甲" }"#),
                reason: None,
            },
            PatchOp::Replace {
                path: "/备注".into(),
                value: json!(r#"["不该强转成数组"]"#),
                reason: None,
            },
        ];
        vars.apply_patches(&ops).unwrap();
        assert_eq!(vars.get_value("背包"), Some(&json!(["木剑", "红药水"])));
        assert_eq!(
            vars.get_value("装备"),
            Some(&json!({ "武器": "铁剑", "防具": "皮甲" }))
        );
        // 原先是字符串槽位时保持原样，不误转
        assert_eq!(vars.get_value("备注"), Some(&json!(r#"["不该强转成数组"]"#)));
    }

    #[test]
    fn lenient_apply_isolates_bad_op_and_guards_root_object() {
        let mut vars = AssistantVars::from_value(json!({
            "金币": 50,
            "名称": "旅人"
        }));
        let ops = vec![
            PatchOp::Delta {
                path: "/金币".into(),
                value: 20.0,
                reason: None,
            },
            // 对字符串做 delta → 失败，应仅跳过本条
            PatchOp::Delta {
                path: "/名称".into(),
                value: 5.0,
                reason: None,
            },
            // 非法用 null 覆写根变量树 → 拒绝
            PatchOp::Replace {
                path: "stat_data".into(),
                value: Value::Null,
                reason: None,
            },
            PatchOp::Replace {
                path: "/心情".into(),
                value: json!("愉快"),
                reason: None,
            },
        ];
        let (applied, warnings) = vars.apply_patches_lenient(&ops);
        assert_eq!(applied, 2);
        assert_eq!(warnings.len(), 2);
        assert_eq!(vars.get_value("金币"), Some(&json!(70.0)));
        assert_eq!(vars.get_value("心情"), Some(&json!("愉快")));
        assert!(vars.tree().is_object());
    }

    #[test]
    fn rfc6902_insert_splices_arrays_appends_dash_and_sets_object_key_without_delta() {
        let mut vars = AssistantVars::from_value(json!({
            "items": ["a", "b", "c"],
            "hp": 10
        }));
        let ops = vec![
            PatchOp::Insert {
                path: "/items/1".into(),
                value: json!("inserted"),
                reason: None,
            },
            PatchOp::Insert {
                path: "/items/-".into(),
                value: json!("tail"),
                reason: None,
            },
            PatchOp::Insert {
                path: "/items/99".into(),
                value: json!("oob_tail"),
                reason: None,
            },
            PatchOp::Insert {
                path: "/hp".into(),
                value: json!(50),
                reason: None,
            },
            PatchOp::Insert {
                path: "/meta/tag".into(),
                value: json!("new"),
                reason: None,
            },
        ];
        vars.apply_patches(&ops).unwrap();
        assert_eq!(
            vars.get_value("items"),
            Some(&json!(["a", "inserted", "b", "c", "tail", "oob_tail"]))
        );
        assert_eq!(
            vars.get_value("hp"),
            Some(&json!(50)),
            "RFC 6902 add/insert 设值 50,绝非增量 10+50"
        );
        assert_eq!(vars.get_value("meta.tag"), Some(&json!("new")));
    }
}
