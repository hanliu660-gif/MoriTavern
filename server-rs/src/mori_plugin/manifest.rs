use super::*;
const CAPABILITIES: &[&str] = &[
    "ui",
    "theme",
    "chat.read",
    "chat.draft",
    "chat.write",
    "character.read",
    "character.write",
    "worldbook.read",
    "worldbook.write",
    "memory.read",
    "memory.write",
    "variables.read",
    "variables.write",
    "model",
    "events",
    "storage",
    "settings",
    "media",
    "debug",
];
pub(super) fn id(v: &Value) -> Result<&str> {
    let s = label(v, 64)?;
    let mut parts = s.split('.');
    let valid = |part: &str| {
        let b = part.as_bytes();
        !b.is_empty()
            && b.first() != Some(&b'-')
            && b.last() != Some(&b'-')
            && b.iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
    };
    require(
        s.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            && s.contains('.')
            && parts.all(valid),
        "manifest.json 的 id 需为小写分段标识，例如 org.example。",
    )?;
    Ok(s)
}

pub(super) fn version(s: &str) -> Result<[u64; 3]> {
    const MSG: &str = "version 与 minHostVersion 必须是三个非负十进制整数，例如 1.0.0。";
    let mut parts = s.split('.');
    let mut out = [0; 3];
    for slot in &mut out {
        let digits = parts.next().ok_or_else(|| bad(MSG))?;
        require(
            !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()),
            MSG,
        )?;
        *slot = digits.parse().map_err(|_| bad(MSG))?;
    }
    require(parts.next().is_none(), MSG)?;
    Ok(out)
}
pub(super) fn verify(mf: &Value) -> Result<()> {
    fields(
        mf,
        &[
            "apiVersion",
            "id",
            "name",
            "author",
            "version",
            "minHostVersion",
            "entry",
            "types",
            "permissions",
            "assets",
            "settings",
        ],
        &["description"],
    )?;
    require(
        mf["apiVersion"] == 1 && mf["entry"] == "main.js",
        "apiVersion 必须为 1，entry 必须指向 main.js。",
    )?;
    id(&mf["id"])?;
    label(&mf["name"], 80)?;
    label(&mf["author"], 80)?;
    if let Some(d) = mf.get("description") {
        text(d, 1000)?;
    }
    version(label(&mf["version"], 64)?)?;
    let min = version(label(&mf["minHostVersion"], 64)?)?;
    require(
        min <= version(HOST)?,
        "minHostVersion 高于当前宿主版本，请升级森屿后再试。",
    )?;
    let permissions = unique_strings(&mf["permissions"], CAPABILITIES.len())?;
    require(
        permissions.iter().all(|p| CAPABILITIES.contains(p)),
        "permissions 包含不支持的能力。",
    )?;
    let types = unique_strings(&mf["types"], 4)?;
    require(!types.is_empty(), "types 至少需要一类。")?;
    for t in types {
        match t {
            "theme" => require(permissions.contains(&"theme"), "主题缺少 theme 权限。")?,
            "panel" => require(permissions.contains(&"ui"), "面板缺少 ui 权限。")?,
            "story" | "utility" => (),
            _ => return Err(bad("types 含未知类型。")),
        }
    }
    unique_strings(&mf["assets"], 64)?;
    let settings = object(&mf["settings"])?;
    require(settings.len() <= 32, "settings 最多 32 条。")?;
    require(
        settings.is_empty() || permissions.contains(&"settings"),
        "声明设置项必须具备 settings 能力。",
    )?;
    for (name, spec) in settings {
        key(name)?;
        let kind = label(&spec["type"], 20)?;
        match kind {
            "number" => fields(spec, &["type", "label", "default", "min", "max"], &[])?,
            "select" => {
                fields(spec, &["type", "label", "default", "options"], &[])?;
                let choices = unique_strings(&spec["options"], 32)?;
                require(!choices.is_empty(), "select 至少需要一个选项。")?;
                for value in list(&spec["options"], 32)? {
                    label(value, 80)?;
                }
            }
            "boolean" | "text" => fields(spec, &["type", "label", "default"], &[])?,
            _ => return Err(bad("settings.type 无效。")),
        }
        label(&spec["label"], 80)?;
        check_value(spec, &spec["default"])?;
    }
    Ok(())
}

fn check_value(spec: &Value, value: &Value) -> Result<()> {
    let valid = match spec["type"].as_str() {
        Some("number") => {
            let x = number(value)?;
            number(&spec["min"])? <= x && x <= number(&spec["max"])?
        }
        Some("text") => text(value, 2048).is_ok(),
        Some("boolean") => value.is_boolean(),
        Some("select") => list(&spec["options"], 32)?.contains(value),
        _ => false,
    };
    require(valid, "settings 的值或默认值不符合设置定义。")
}

pub(super) fn check_settings(mf: &Value, settings: &Value) -> Result<()> {
    let schema = object(&mf["settings"])?;
    require(
        object(settings)?.len() == schema.len(),
        "settings 需一次提交所有已声明的项目。",
    )?;
    for (name, spec) in schema {
        check_value(spec, &settings[name])?;
    }
    Ok(())
}

pub(super) fn migrate(mf: &Value, old: &Value) -> Result<Value> {
    let mut out = json!({});
    for (name, spec) in object(&mf["settings"])? {
        let previous = &old["settings"][name];
        let matched = old["manifest"]["settings"][name]["type"] == spec["type"]
            && check_value(spec, previous).is_ok();
        out[name] = if matched {
            previous.clone()
        } else {
            spec["default"].clone()
        };
    }
    Ok(out)
}
