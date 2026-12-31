// 全会话艺术画廊聚合检索 + 纸质书页式自包含 HTML 图文纪念集导出（从 image_gen/mod.rs 拆出）。
use serde::Serialize;
use std::collections::HashSet;
use std::time::SystemTime;

use crate::services::image_service::ImageService;
use crate::services::session_service::SessionService;

use super::config::{GeneratedImageItem, GeneratedImageSlot, ImageGenConfig};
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

// 与 get_messages(...).rev() 同序。只取图像所需的两列，达到上限后不再
// 读取较早的记录。SQL 不能直接 LIMIT，单行可能没有图片、含多张或有重复版本。
fn visit_gallery_slots(
    sessions: &SessionService,
    session_id: &str,
    mut visit: impl FnMut(i64, GeneratedImageSlot) -> bool,
) -> Result<(), String> {
    let conn = sessions.db().read()?;
    let mut query = conn
        .prepare_cached(
            "SELECT id, extra FROM messages
             WHERE session_id = ?1 AND extra NOT IN ('{}', '', 'null')
             ORDER BY id DESC",
        )
        .map_err(|e| e.to_string())?;
    let mut rows = query.query([session_id]).map_err(|e| e.to_string())?;
    while let Some(row) = rows.next().map_err(|e| e.to_string())? {
        let (Ok(id), Ok(rusqlite::types::ValueRef::Text(raw))) = (row.get(0), row.get_ref(1))
        else {
            continue;
        };
        let Ok(extra) = serde_json::from_slice(raw) else {
            continue;
        };
        for slot in read_slots_from_extra(&extra) {
            if !visit(id, slot) {
                return Ok(());
            }
        }
    }
    Ok(())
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
        let result = visit_gallery_slots(sessions, &s.id, |message_id, slot| {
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
                    message_id,
                    slot_id: slot.slot_id.clone(),
                    swipe_index: slot.swipe_index,
                    item: item.clone(),
                });
                if entries.len() >= cap {
                    return false;
                }
            }
            true
        });
        if let Err(error) = result {
            tracing::warn!(error, "读取会话画廊失败，保留其余可用作品");
        }
        if entries.len() >= cap {
            break;
        }
    }

    // 自由生图及挂载失败的成品才有独立归档名。不能凭扩展名将附件、头像当作作品。
    if session_id.is_none_or(str::is_empty)
        && character_id.is_none_or(str::is_empty)
        && rating_filter.is_none()
    {
        if let Ok(files) = disk_images(images, &seen_ids, false) {
            let archived = files
                .into_iter()
                .take(cap)
                .map(|file| disk_entry(file, false));
            entries.extend(archived);
            entries.sort_by_cached_key(|e| {
                std::cmp::Reverse(chrono::DateTime::parse_from_rfc3339(&e.item.created_at).ok())
            });
            entries.truncate(cap);
        }
    }
    entries
}

fn is_archived(name: &str) -> bool {
    name.strip_prefix("mori-art-")
        .and_then(|s| s.split_once('.'))
        .is_some_and(|(id, _)| id.len() == 36 && uuid::Uuid::parse_str(id).is_ok())
}

fn disk_images(
    images: &ImageService,
    seen: &HashSet<String>,
    history: bool,
) -> Result<Vec<(SystemTime, String)>, String> {
    let files = match std::fs::read_dir(images.dir()) {
        Ok(files) => files,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err("未能读取图片目录。".into()),
    };
    let mut out = Vec::new();
    for entry in files.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !is_gallery_image_file(&name)
            || is_archived(&name) == history
            || seen.contains(&name)
            || images.file_path(&name).is_none()
            || !entry.file_type().is_ok_and(|t| t.is_file())
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        out.push((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), name));
    }
    out.sort_unstable_by(|a, b| b.cmp(a));
    Ok(out)
}

fn disk_entry((mtime, name): (SystemTime, String), history: bool) -> GalleryEntry {
    GalleryEntry {
        session_id: String::new(),
        session_title: if history {
            "本地历史图片"
        } else {
            "图库归档"
        }
        .into(),
        character_id: String::new(),
        character_name: if history {
            "本地历史图片"
        } else {
            "本地作品"
        }
        .into(),
        message_id: 0,
        slot_id: String::new(),
        swipe_index: 0,
        item: GeneratedImageItem {
            mime: mime_from_ext(&name).into(),
            id: name,
            width: 0,
            height: 0,
            aspect: String::new(),
            prompt: String::new(),
            negative_prompt: String::new(),
            raw_scene: None,
            caption: Some(
                if history {
                    "未分类图片"
                } else {
                    "画廊作品"
                }
                .into(),
            ),
            provider: "local".into(),
            model: String::new(),
            seed: 0,
            rating: None,
            elapsed_ms: 0,
            created_at: chrono::DateTime::<chrono::Utc>::from(mtime).to_rfc3339(),
        },
    }
}

// 只在用户主动选「本地历史图片」时访问。只读消息中的作品标识，避免把全部消息正文载入内存。
pub(super) fn local_history(
    sessions: &SessionService,
    images: &ImageService,
    offset: usize,
    limit: usize,
) -> Result<(Vec<GalleryEntry>, usize), String> {
    const FAILED: &str = "未能核对已有作品，请稍后重试。";
    let mut seen = HashSet::new();
    {
        let conn = sessions.db().read().map_err(|_| FAILED)?;
        let mut query = conn
            .prepare(
                "SELECT DISTINCT json_extract(item.value, '$.id')
             FROM messages AS m, json_each(m.extra,'$.generated_images') AS slot,
                  json_each(slot.value,'$.items') AS item
             WHERE json_valid(m.extra) AND json_extract(item.value, '$.id') IS NOT NULL",
            )
            .map_err(|_| FAILED)?;
        let ids = query
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|_| FAILED)?;
        for id in ids {
            seen.insert(id.map_err(|_| FAILED)?);
        }
    }
    let files = disk_images(images, &seen, true)?;
    let total = files.len();
    let items = files
        .into_iter()
        .skip(offset)
        .take(limit.clamp(1, 500))
        .map(|v| disk_entry(v, true))
        .collect();
    Ok((items, total))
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
