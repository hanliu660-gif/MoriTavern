// 全会话艺术画廊聚合检索 + 纸质书页式自包含 HTML 图文纪念集导出（从 image_gen/mod.rs 拆出）。
use serde::Serialize;
use std::collections::HashSet;

use crate::services::image_service::ImageService;
use crate::services::session_service::SessionService;

use super::config::{GeneratedImageItem, ImageGenConfig};
use super::tags::strip_image_tags_for_context;

#[derive(Debug, Clone, Serialize)]
pub struct GalleryEntry {
    pub session_id: String,
    pub session_title: String,
    pub character_id: String,
    pub character_name: String,
    pub message_id: i64,
    pub slot_id: String,
    pub swipe_index: usize,
    pub item: GeneratedImageItem,
}

fn is_gallery_image_file(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
        || lower.ends_with(".gif")
}

fn mime_from_ext(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else {
        "image/png"
    }
}

pub fn list_gallery(
    sessions: &SessionService,
    images: &ImageService,
    session_id: Option<&str>,
    character_id: Option<&str>,
    rating: Option<&str>,
    limit: usize,
) -> Vec<GalleryEntry> {
    let mut entries = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let all_sessions = sessions.list_all();
    let cap = limit.clamp(1, 500);
    let rating_filter = rating.filter(|v| !v.is_empty() && *v != "all");

    for s in all_sessions {
        if let Some(sid) = session_id.filter(|v| !v.is_empty()) {
            if s.id != sid {
                continue;
            }
        }
        if let Some(cid) = character_id.filter(|v| !v.is_empty()) {
            if s.character_id != cid {
                continue;
            }
        }
        let msgs = sessions.get_messages(&s.id);
        for m in msgs.into_iter().rev() {
            let slots = read_slots_from_extra(&m.extra);
            for slot in slots {
                // 优先排入当前激活版本，再补入同槽位其余重绘/历史版本（按 id 去重）
                let mut ordered: Vec<&GeneratedImageItem> = Vec::with_capacity(slot.items.len());
                if let Some(active) = slot.items.get(slot.active_index) {
                    ordered.push(active);
                }
                for (idx, it) in slot.items.iter().enumerate().rev() {
                    if idx != slot.active_index {
                        ordered.push(it);
                    }
                }
                for item in ordered {
                    if !seen_ids.insert(item.id.clone()) {
                        continue;
                    }
                    if let Some(rf) = rating_filter {
                        let actual = item.rating.as_deref().unwrap_or("sfw");
                        if actual != rf {
                            continue;
                        }
                    }
                    entries.push(GalleryEntry {
                        session_id: s.id.clone(),
                        session_title: s.title.clone(),
                        character_id: s.character_id.clone(),
                        character_name: s
                            .character_name
                            .clone()
                            .unwrap_or_else(|| "未知角色".to_string()),
                        message_id: m.id,
                        slot_id: slot.slot_id.clone(),
                        swipe_index: slot.swipe_index,
                        item: item.clone(),
                    });
                    if entries.len() >= cap {
                        return entries;
                    }
                }
            }
        }
    }

    // 「全部作品」视图下补充扫描 outputs/images 目录中的自由生图、同步图与历史归档图，
    // 避免已落盘/已同步的作品因未绑定当前消息槽而隐身。
    let is_all_scope = session_id.is_none_or(|v| v.is_empty())
        && character_id.is_none_or(|v| v.is_empty())
        && rating_filter.is_none();
    if is_all_scope && entries.len() < cap {
        if let Ok(rd) = std::fs::read_dir(images.dir()) {
            let mut disk_files: Vec<(std::time::SystemTime, String)> = Vec::new();
            for ent in rd.flatten() {
                let p = ent.path();
                if !p.is_file() {
                    continue;
                }
                let Some(name) = p.file_name().and_then(|s| s.to_str()).map(str::to_string) else {
                    continue;
                };
                if !is_gallery_image_file(&name) || seen_ids.contains(&name) {
                    continue;
                }
                let mtime = ent
                    .metadata()
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                disk_files.push((mtime, name));
            }
            disk_files.sort_by_key(|b| std::cmp::Reverse(b.0));
            for (mtime, name) in disk_files {
                if !seen_ids.insert(name.clone()) {
                    continue;
                }
                let created_at = chrono::DateTime::<chrono::Utc>::from(mtime).to_rfc3339();
                entries.push(GalleryEntry {
                    session_id: String::new(),
                    session_title: "图库归档".to_string(),
                    character_id: String::new(),
                    character_name: "本地作品".to_string(),
                    message_id: 0,
                    slot_id: String::new(),
                    swipe_index: 0,
                    item: GeneratedImageItem {
                        id: name.clone(),
                        mime: mime_from_ext(&name).to_string(),
                        width: 0,
                        height: 0,
                        aspect: String::new(),
                        prompt: String::new(),
                        negative_prompt: String::new(),
                        raw_scene: None,
                        caption: Some("画廊作品".to_string()),
                        provider: "local".to_string(),
                        model: String::new(),
                        seed: 0,
                        rating: None,
                        elapsed_ms: 0,
                        created_at,
                    },
                });
                if entries.len() >= cap {
                    break;
                }
            }
        }
    }

    entries
}

pub fn export_illustrated_html(
    sessions: &SessionService,
    images: &ImageService,
    cfg: &ImageGenConfig,
    session_id: &str,
) -> Result<String, String> {
    let session = sessions
        .get(session_id)
        .ok_or_else(|| "未找到该会话".to_string())?;
    let msgs = sessions.get_messages(session_id);

    let mut body_html = String::new();
    let mut fig_no = 0usize;
    for m in msgs {
        let role_label = match m.role.as_str() {
            "user" => "旅人",
            "assistant" => "叙事",
            _ => "旁白",
        };
        let cleaned = strip_image_tags_for_context(&m.content, &cfg.tag_rules);
        let escaped = html_escape(&cleaned).replace('\n', "<br>");
        body_html.push_str(&format!(
            "<article class=\"entry role-{}\"><div class=\"meta\">{}</div><div class=\"prose\">{}</div>",
            html_escape(&m.role),
            role_label,
            escaped
        ));

        let slots = read_slots_from_extra(&m.extra);
        for slot in slots {
            if let Some(item) = slot
                .items
                .get(slot.active_index)
                .or_else(|| slot.items.last())
            {
                if let Ok(data_url) = images.resolve_data_url(&item.id) {
                    fig_no += 1;
                    let cap = item
                        .caption
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or("插画");
                    body_html.push_str(&format!(
                        "<figure class=\"plate\"><img src=\"{data_url}\" alt=\"{}\"/><figcaption>Fig. {:02} · {}</figcaption></figure>",
                        html_escape(cap),
                        fig_no,
                        html_escape(cap)
                    ));
                }
            }
        }
        body_html.push_str("</article>\n");
    }

    Ok(format!(
        "<!DOCTYPE html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"/><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"/><title>{} · MoriTavern 图文集</title><style>\
         body{{margin:0;background:#f5efe4;color:#27221d;font-family:'Noto Serif SC','Songti SC',Georgia,serif;line-height:1.85;}}\
         main{{max-width:740px;margin:40px auto;padding:48px 56px;background:#fcf8f0;box-shadow:0 16px 48px rgba(39,34,29,.12);border:1px solid #dfd5c3;}}\
         h1{{font-size:1.75rem;margin:0 0 8px;letter-spacing:.04em;border-bottom:3px double #c8b89d;padding-bottom:14px;}}\
         .sub{{color:#7c6d5d;font-size:.88rem;margin-bottom:32px;}}\
         .entry{{margin:26px 0;}}\
         .meta{{font-size:.76rem;letter-spacing:.12em;text-transform:uppercase;color:#8c3b32;margin-bottom:6px;}}\
         .role-user .prose{{padding:12px 16px;background:#f3ebdc;border-left:3px solid #8c3b32;}}\
         figure.plate{{margin:24px auto;text-align:center;padding:12px;border:1px solid #d5c7b0;background:#fffdf8;}}\
         figure.plate img{{max-width:100%;max-height:78vh;display:block;margin:0 auto;}}\
         figcaption{{margin-top:10px;font-size:.86rem;font-style:italic;color:#6b5c4d;}}\
         @media print{{body{{background:#fff;}}main{{box-shadow:none;border:none;margin:0;padding:16px;}}}}\
         </style></head><body><main><h1>{}</h1><div class=\"sub\">森屿酒馆典藏图文纪念集 · 共 {} 幅插画</div>{}</main></body></html>",
        html_escape(&session.title),
        html_escape(&session.title),
        fig_no,
        body_html
    ))
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(super) fn active_vibe_items(cfg: &super::ImageGenConfig) -> Vec<super::NaiVibeItem> {
    let Some(gid) = cfg.active_vibe_group_id.as_deref() else {
        return Vec::new();
    };
    cfg.nai_vibes
        .iter()
        .find(|g| g.id == gid)
        .map(|g| {
            g.items
                .iter()
                .filter(|v| v.enabled && !v.encoding.trim().is_empty())
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn current_swipe_index(extra: &serde_json::Value) -> usize {
    extra
        .get("swipe_id")
        .or_else(|| extra.get("swipe_index"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize
}

pub fn read_slots_from_extra(extra: &serde_json::Value) -> Vec<super::GeneratedImageSlot> {
    extra
        .get("generated_images")
        .and_then(|v| serde_json::from_value::<Vec<super::GeneratedImageSlot>>(v.clone()).ok())
        .unwrap_or_default()
}
