//! 运行前构造权限过滤后的输入，返回后逐项复核所有动作。这里只接受提案，
//! 事件、资料修改、费用和媒体选择的最终确认由宿主处理。
use super::*;
use std::collections::HashSet;
const OBSERVABLE: &[&str] = &["message", "character", "theme", "session"];
const MAX_SAFE: u64 = 9_007_199_254_740_991;

fn safe_json(value: &Value, depth: u8) -> Result<()> {
    require(depth <= 32, "JSON 嵌套超过 32 层。")?;
    match value {
        Value::Object(obj) => {
            for (k, v) in obj {
                require(!reserved(k) && !k.contains('\0'), "JSON 包含保留键。")?;
                safe_json(v, depth + 1)?;
            }
        }
        Value::Array(a) => {
            for v in a {
                safe_json(v, depth + 1)?;
            }
        }
        // JSON 中的 1e21、9007199254740992.0 解析为浮点数，在 JS 里仍然是整数。
        Value::Number(n) => {
            require(
                n.as_f64().is_some_and(|num| {
                    num.is_finite() && (num.fract() != 0.0 || num.abs() <= MAX_SAFE as f64)
                }),
                "整数超出脚本可精确处理范围。",
            )?;
        }
        _ => (),
    }
    Ok(())
}

pub(super) fn storage(v: &Value) -> Result<()> {
    json_size(v, 64 * KIB)?;
    let map = object(v)?;
    require(map.len() <= 128, "插件存储最多 128 项。")?;
    for name in map.keys() {
        key(name)?;
        let inner = name
            .strip_prefix("s.")
            .or_else(|| name.strip_prefix("v."))
            .ok_or_else(|| bad("存储键没有有效的作用域。"))?;
        key(inner)?;
    }
    safe_json(v, 0)
}

fn data_key(v: &Value) -> Result<&str> {
    label(v, 256)
}
fn message_id(v: &Value) -> Result<()> {
    require(
        v.as_u64().is_some_and(|n| (1..=MAX_SAFE).contains(&n)),
        "消息 id 必须是正整数。",
    )
}

pub(super) fn context(mf: &Value, input: &Value) -> Result<Value> {
    json_size(input, 256 * KIB)?;
    fields(
        input,
        &["appearance"],
        &[
            "session",
            "messages",
            "character",
            "entries",
            "memories",
            "variables",
        ],
    )?;
    let a = &input["appearance"];
    fields(a, &["dark", "theme", "mobile"], &[])?;
    boolean(&a["dark"])?;
    label(&a["theme"], 80)?;
    boolean(&a["mobile"])?;
    let mut context = json!({"appearance":a});
    const LENGTH: usize = 256 * KIB;
    for (domain, cap) in [
        ("session", "chat.read"),
        ("messages", "chat.read"),
        ("character", "character.read"),
        ("entries", "worldbook.read"),
        ("memories", "memory.read"),
        ("variables", "variables.read"),
    ] {
        let Some(value) = input.get(domain) else {
            continue;
        };
        match domain {
            "session" => {
                fields(value, &["id", "title"], &[])?;
                data_key(&value["id"])?;
                text(&value["title"], LENGTH)?;
            }
            "messages" => {
                for message in list(value, 8192)? {
                    fields(message, &["id", "role", "content"], &[])?;
                    message_id(&message["id"])?;
                    member(&message["role"], &["user", "assistant", "system"])?;
                    text(&message["content"], LENGTH)?;
                }
            }
            "character" => {
                fields(value, &["id", "name", "description", "firstMes"], &[])?;
                data_key(&value["id"])?;
                for field in ["name", "description", "firstMes"] {
                    text(&value[field], LENGTH)?;
                }
            }
            "entries" | "memories" => {
                for entry in list(value, 8192)? {
                    if domain == "entries" {
                        fields(entry, &["id", "title", "content"], &[])?;
                        text(&entry["title"], LENGTH)?;
                    } else {
                        fields(entry, &["id", "content"], &[])?;
                    }
                    data_key(&entry["id"])?;
                    text(&entry["content"], LENGTH)?;
                }
            }
            "variables" => {
                for name in object(value)?.keys() {
                    key(name)?;
                }
                safe_json(value, 0)?;
            }
            _ => return Err(bad("无效的上下文。")),
        }
        if capability(mf, cap) {
            context[domain] = value.clone();
        }
    }
    Ok(context)
}

pub(super) fn event<'a>(mf: &Value, v: &'a Value) -> Result<&'a str> {
    fields(v, &["type"], &["id", "text", "ok", "media"])?;
    let kind = label(&v["type"], 32)?;
    match kind {
        "start" | "stop" | "settings" | "result" => (),
        "action" => {
            key(label(&v["id"], 64)?)?;
        }
        "mediaResult" => needed(mf, "media")?,
        "modelResult" => needed(mf, "model")?,
        name if OBSERVABLE.contains(&name) => needed(mf, "events")?,
        _ => return Err(bad("不支持的插件事件。")),
    }
    if let Some(id) = v.get("id") {
        require(kind == "action", "只有控件点击可以携带 id。")?;
        key(label(id, 64)?)?;
    }
    if let Some(t) = v.get("text") {
        text(
            t,
            if kind == "modelResult" {
                64 * KIB
            } else {
                4096
            },
        )?;
        require(
            !matches!(kind, "message" | "session" | "character"),
            "普通通知事件不可携带正文。",
        )?;
    }
    if let Some(ok) = v.get("ok") {
        boolean(ok)?;
    }
    if let Some(media) = v.get("media") {
        require(kind == "mediaResult", "只有用户选取媒体后才允许传入媒体。")?;
        media::user_media(media)?;
    }
    Ok(kind)
}
fn picture(mf: &Value, v: &Value) -> Result<()> {
    let path = label(v, 120)?;
    require(
        media::picture(path) && list(&mf["assets"], 64)?.contains(v),
        "只允许引用插件包已声明的图片。",
    )
}
fn palette(mf: &Value, v: &Value) -> Result<()> {
    let colors = [
        "background",
        "surface",
        "text",
        "accent",
        "button",
        "buttonText",
    ];
    fields(v, &colors, &["image", "decoration"])?;
    for field in colors {
        let color = label(&v[field], 7)?;
        require(
            color.len() == 7
                && color.starts_with('#')
                && color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit),
            "主题颜色必须是 #RRGGBB。",
        )?;
    }
    for field in ["image", "decoration"] {
        if let Some(image) = v.get(field) {
            picture(mf, image)?;
        }
    }
    Ok(())
}
fn theme(mf: &Value, v: &Value) -> Result<()> {
    needed(mf, "theme")?;
    require(
        list(&mf["types"], 4)?.iter().any(|t| t == "theme"),
        "请在 types 中声明 theme。",
    )?;
    fields(v, &["light", "dark", "font"], &["radius"])?;
    palette(mf, &v["light"])?;
    palette(mf, &v["dark"])?;
    member(&v["font"], &["system", "serif", "sans-serif", "monospace"])?;
    if let Some(radius) = v.get("radius") {
        require(
            radius.as_u64().is_some_and(|n| n <= 32),
            "主题圆角必须是 0 到 32 的整数。",
        )?;
    }
    Ok(())
}

fn controls(mf: &Value, v: &Value, panels: bool) -> Result<()> {
    let mut ids = HashSet::new();
    for item in list(v, 8)? {
        needed(mf, "ui")?;
        let id = key(label(&item["id"], 64)?)?;
        require(ids.insert(id), "同组控件 id 重复。")?;
        if panels {
            panel(mf, item)?;
        } else {
            fields(item, &["id", "label"], &[])?;
            label(&item["label"], 80)?;
        }
    }
    Ok(())
}
fn panel(mf: &Value, v: &Value) -> Result<()> {
    fields(v, &["id", "title", "text"], &["image", "buttons"])?;
    key(label(&v["id"], 64)?)?;
    label(&v["title"], 120)?;
    text(&v["text"], 4096)?;
    if let Some(image) = v.get("image") {
        picture(mf, image)?;
    }
    if let Some(buttons) = v.get("buttons") {
        controls(mf, buttons, false)?;
    }
    Ok(())
}

fn action(mf: &Value, v: &Value, kind: &str) -> Result<()> {
    let permission = match kind {
        "ui.toast" | "ui.dialog" | "plugin.uninstall" => "ui",
        "chat.draft" => "chat.draft",
        "chat.edit" => "chat.write",
        "character.update" => "character.write",
        "worldbook.update" => "worldbook.write",
        "memory.add" | "memory.update" => "memory.write",
        "variables.set" => "variables.write",
        "model.generate" => "model",
        "media.pick" => "media",
        _ => return Err(bad("不支持的插件动作。")),
    };
    needed(mf, permission)?;
    match kind {
        "ui.dialog" => {
            fields(v, &["type", "panel"], &[])?;
            panel(mf, &v["panel"])?;
        }
        "ui.toast" | "chat.draft" | "memory.add" => {
            fields(v, &["type", "text"], &[])?;
            let value = text(&v["text"], 4096)?;
            require(
                kind == "chat.draft" || !value.trim().is_empty(),
                "操作内容不能为空。",
            )?;
        }
        "chat.edit" | "memory.update" | "worldbook.update" => {
            fields(v, &["type", "id", "text"], &[])?;
            if kind == "chat.edit" {
                message_id(&v["id"])?;
            } else {
                data_key(&v["id"])?;
            }
            require(
                !text(&v["text"], 4096)?.trim().is_empty(),
                "修改内容不能为空。",
            )?;
        }
        "character.update" => {
            fields(v, &["type", "patch"], &[])?;
            let patch = &v["patch"];
            fields(patch, &[], &["name", "description", "firstMes"])?;
            require(!object(patch)?.is_empty(), "角色修改不可为空。")?;
            if let Some(name) = patch.get("name") {
                label(name, 80)?;
            }
            for prop in ["description", "firstMes"] {
                if let Some(s) = patch.get(prop) {
                    text(s, 4096)?;
                }
            }
        }
        "variables.set" => {
            fields(v, &["type", "key", "value"], &[])?;
            key(label(&v["key"], 64)?)?;
            json_size(&v["value"], 64 * KIB)?;
            safe_json(&v["value"], 0)?;
        }
        "media.pick" => {
            fields(v, &["type", "kind"], &[])?;
            member(&v["kind"], &["image", "audio"])?;
        }
        "model.generate" => {
            fields(v, &["type", "prompt", "maxTokens"], &[])?;
            require(
                !text(&v["prompt"], 4096)?.trim().is_empty(),
                "模型提示词不能为空。",
            )?;
            require(
                v["maxTokens"]
                    .as_u64()
                    .is_some_and(|n| (1..=4096).contains(&n)),
                "模型输出上限需为 1 至 4096 的整数。",
            )?;
        }
        "plugin.uninstall" => fields(v, &["type"], &[])?,
        _ => return Err(bad("不支持的插件动作。")),
    }
    Ok(())
}

pub(super) fn reply(mf: &Value, event: &str, v: &Value) -> Result<()> {
    json_size(v, 256 * KIB)?;
    fields(
        v,
        &["view", "actions", "subscriptions", "storage", "logs"],
        &[],
    )?;
    let view = &v["view"];
    fields(view, &["buttons", "panels", "shortcuts"], &["theme"])?;
    controls(mf, &view["buttons"], false)?;
    controls(mf, &view["shortcuts"], false)?;
    controls(mf, &view["panels"], true)?;
    if let Some(t) = view.get("theme") {
        theme(mf, t)?;
    }
    storage(&v["storage"])?;
    if !object(&v["storage"])?.is_empty() {
        needed(mf, "storage")?;
    }
    for name in unique_strings(&v["subscriptions"], OBSERVABLE.len())? {
        needed(mf, "events")?;
        require(OBSERVABLE.contains(&name), "无效的订阅类型。")?;
    }
    for line in list(&v["logs"], 32)? {
        needed(mf, "debug")?;
        fields(line, &["level", "text"], &[])?;
        member(&line["level"], &["info", "warn", "error"])?;
        text(&line["text"], 512)?;
    }
    let mut issued = false;
    for item in list(&v["actions"], 8)? {
        let kind = label(&item["type"], 32)?;
        if !matches!(kind, "ui.toast" | "ui.dialog") {
            if event != "action" || issued {
                return Err(forbid("每次点击只能提出一次需要宿主处理的操作。"));
            }
            issued = true;
        }
        action(mf, item, kind)?;
    }
    Ok(())
}
