// 副 API 导演服务（复用 Kedai 既有 ConnectorPool，零重复配置 LLM）：
//   1. direct_scene: 阅读最近剧情 + 目标楼层/划词片段 + 角色外貌库 → 输出结构化出图方案
//   2. rewrite_prompt (Milestone B): 自然语言中文微调指令 → 精准改写正/负向提示词
//   3. extract_character_dna (Milestone B): 从角色卡与世界书一键提炼永久体征 + 多套服装
//   4. bind_comfy_workflow (Milestone C): 分析 ComfyUI API JSON，产出节点绑定建议与 Diff 预览
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::watch;

use crate::connectors::Connector;
use crate::models::types::{GenerationParams, ImageRef, LlmMessage, LlmStreamChunk};

use super::config::{
    CharacterDnaEntry, CharacterOutfit, ComfyNodeBindings, ImageProviderKind, PromptDirectorConfig,
    StylePreset,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectedScene {
    #[serde(default = "default_true")]
    pub should_illustrate: bool,
    #[serde(default)]
    pub caption: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub negative_prompt: String,
    #[serde(default = "default_aspect")]
    pub aspect: String,
    #[serde(default = "default_sfw")]
    pub rating: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RewrittenPrompt {
    pub prompt: String,
    #[serde(default)]
    pub negative_prompt: String,
    #[serde(default)]
    pub caption: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComfyBindingDiffItem {
    pub role: String,
    pub node_id: String,
    pub class_type: String,
    pub field: String,
    pub current_preview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComfyBindingProposal {
    pub bindings: ComfyNodeBindings,
    pub diff: Vec<ComfyBindingDiffItem>,
    pub used_llm: bool,
}

fn default_true() -> bool {
    true
}
fn default_aspect() -> String {
    "2:3".to_string()
}
fn default_sfw() -> String {
    "sfw".to_string()
}

/// 按模型名与引擎类型智能判断是否偏好 Danbooru Tag（覆盖公益站承载的二次元 SDXL/Illustrious/Anima 系模型）。
fn model_prefers_danbooru(provider_kind: &ImageProviderKind, model_name: &str) -> bool {
    if provider_kind.prefers_danbooru_tags() {
        return true;
    }
    let m = model_name.trim().to_ascii_lowercase();
    if m.is_empty() {
        return false;
    }
    [
        "anime",
        "anima",
        "moss",
        "mengyi",
        "illustrious",
        "noob",
        "pony",
        "animagine",
        "sdxl",
        "nai",
        "kohaku",
        "waifu",
    ]
    .iter()
    .any(|kw| m.contains(kw))
}

/// 调用副 API 执行「剧情析图 → 提示词生成」。
#[allow(clippy::too_many_arguments)]
pub async fn direct_scene(
    connector: &Connector,
    director_cfg: &PromptDirectorConfig,
    provider_kind: &ImageProviderKind,
    model_name: &str,
    recent_context: &str,
    target_text: &str,
    dna_summary: &str,
    character_sheet: &str,
    cancel: watch::Receiver<bool>,
) -> Result<DirectedScene, String> {
    let want_tags = match director_cfg.target_dialect.as_str() {
        "danbooru" => true,
        "natural" => false,
        _ => model_prefers_danbooru(provider_kind, model_name),
    };
    let dialect_instruction = if want_tags {
        "Output `prompt` as rich, clean comma-separated English Danbooru/Booru tags ONLY (no prose sentences, NO Chinese/Japanese characters or proper character names). Order: subject count (e.g. `1girl, solo` or `2girls`), camera framing (`medium shot` / `upper body` / `full body`), detailed per-character visual traits (exact hair color/gradient/length/bangs/hairstyle/hair ornaments, eye color/shape/gaze, age/build/skin tone from character sheet & DNA), exact layered outfit & accessories matching the scene, pose & expression (strictly match closed/open eyes), ambient lighting & background."
    } else {
        "Output `prompt` as a rich, vivid, concrete English visual description ONLY (strictly NO Chinese/Japanese text or raw character proper names). Lead with camera framing and the exact character(s) visible in this moment; for EACH visible character, explicitly detail their hair (exact color/gradient, length, bangs, hairstyle, ornaments), eyes (color, shape, gaze, open vs. closed), facial vibe/age/build, exact layered clothing/fabrics/accessories/footwear matching the scene, pose/interaction, and lighting & background."
    };

    let sys = if !director_cfg.system_prompt_override.trim().is_empty() {
        director_cfg.system_prompt_override.clone()
    } else {
        format!(
            "You are an expert illustration art director for anime/interactive fiction.\n\
             Read the character sheet, known DNA, and story excerpt, then produce ONE high-fidelity illustration prompt as strict JSON.\n\
             {dialect_instruction}\n\
             CRITICAL ART DIRECTION RULES:\n\
             1. Focus on the visual/emotional CLIMAX and main character(s) of the excerpt (typically the key encounter or closest view). NEVER let earlier transition props (such as TVs, door frames, window bars, or walls) obstruct or dominate the foreground.\n\
             2. Detailed visual fidelity: For EVERY character who visibly appears in the scene, translate their concrete appearance from the character sheet / DNA into explicit English visual details (hair color/gradient/length/bangs/ornaments, eye color/shape, age/build, signature accessories) combined with EVERY scene-specific detail (exact pose, closed vs. open eyes, expression, layered outfit colors/fabrics, ribbons/bells/hairpins, barefoot vs. shoes, lighting). NEVER collapse a character into a vague phrase like 'a girl' or 'a blue-haired girl'.\n\
             3. Never force absent characters or outdated outfits: Only depict characters who actually appear in the focus scene (do NOT force the user/protagonist or side characters into solo scenes). If the story explicitly states someone changed clothes or removed accessories, follow the story while preserving their immutable face/hair/eye traits.\n\
             4. Strictly English in `prompt`: NEVER output raw Chinese/non-English character names (e.g., never write '矢车菊's ankle') inside `prompt`; either describe them visually in English or use an exact `@角色名` / `@角色名#服装名` macro ONLY when that entry exists in known DNA.\n\
             5. Framing & aspect ratio: prefer vertical portrait (`\"2:3\"` or `\"3:4\"`) with clear unobstructed framing of the character(s) for 1–2 character scenes; ONLY use `\"16:9\"` or `\"3:2\"` for sweeping landscapes or wide panoramic multi-character scenes.\n\
             Return ONLY a JSON object with keys:\n\
             - should_illustrate (boolean)\n\
             - caption (short poetic Chinese title, <= 18 chars)\n\
             - prompt (string)\n\
             - negative_prompt (string, optional extra negatives such as obstructing foreground objects)\n\
             - aspect (one of: \"2:3\", \"3:4\", \"1:1\", \"3:2\", \"16:9\", \"9:16\", \"4:3\")\n\
             - rating (\"sfw\" or \"nsfw\")"
        )
    };

    let user_payload = if director_cfg.use_tool_call_wrap {
        // 社区 ToolCall 语义包装模式：以结构化 JSON 工具参数包裹故事节选
        json!({
            "tool": "illustration_director_context",
            "character_sheet": character_sheet,
            "known_characters": dna_summary,
            "recent_story_summary": recent_context,
            "focus_scene": target_text,
            "task": "Return strictly the illustration JSON object."
        })
        .to_string()
    } else {
        let mut s = String::new();
        if !character_sheet.trim().is_empty() {
            s.push_str("## 当前角色卡原设（务必保持脸型、年龄感、发色、瞳色与标志装饰一致）\n");
            s.push_str(character_sheet.trim());
            s.push_str("\n\n");
        }
        if !dna_summary.trim().is_empty() {
            s.push_str("## 已知角色外貌锚点（可用 @角色名 引用）\n");
            s.push_str(dna_summary.trim());
            s.push_str("\n\n");
        }
        if !recent_context.trim().is_empty() {
            s.push_str("## 近期剧情背景\n");
            s.push_str(recent_context.trim());
            s.push_str("\n\n");
        }
        s.push_str("## 本次需要配图的核心场景\n");
        s.push_str(target_text.trim());
        s
    };

    let raw = call_connector_text(connector, &sys, &user_payload, 0.4, 2048, cancel).await?;
    parse_json_object::<DirectedScene>(&raw).or_else(|_| {
        // 兜底：若模型返回非 JSON 纯英文提示词，直接采纳为 prompt
        let cleaned = raw.trim().to_string();
        if cleaned.is_empty() {
            Err("副 API 返回内容为空".to_string())
        } else {
            Ok(DirectedScene {
                should_illustrate: true,
                caption: target_text.chars().take(16).collect(),
                prompt: cleaned,
                negative_prompt: String::new(),
                aspect: "2:3".to_string(),
                rating: "sfw".to_string(),
            })
        }
    })
}

/// Milestone B：AI 自然语言改图重写（用户用中文说明想怎么改，副 API 精准微调 Prompt）。
pub async fn rewrite_prompt(
    connector: &Connector,
    original_prompt: &str,
    original_negative: &str,
    instruction: &str,
    provider_kind: &ImageProviderKind,
    cancel: watch::Receiver<bool>,
) -> Result<RewrittenPrompt, String> {
    let style_hint = if provider_kind.prefers_danbooru_tags() {
        "Keep English Danbooru tag style."
    } else {
        "Keep vivid English natural-language style."
    };
    let sys = format!(
        "You revise an existing image-generation prompt according to the user's edit request.\n\
         Preserve everything the user did NOT ask to change. {style_hint}\n\
         Return ONLY strict JSON: {{\"prompt\": \"...\", \"negative_prompt\": \"...\", \"caption\": \"short Chinese caption\"}}."
    );
    let user = format!(
        "Original prompt:\n{original_prompt}\n\nOriginal negative:\n{original_negative}\n\nUser edit request:\n{instruction}"
    );
    let raw = call_connector_text(connector, &sys, &user, 0.3, 900, cancel).await?;
    parse_json_object::<RewrittenPrompt>(&raw).or_else(|_| {
        Ok(RewrittenPrompt {
            prompt: raw.trim().to_string(),
            negative_prompt: original_negative.to_string(),
            caption: String::new(),
        })
    })
}

/// Milestone B：从角色卡描述、绑定世界书与可选角色立绘（图文双读，不支持视觉时自动回退纯文本）一键提炼结构化角色外貌 DNA。
pub async fn extract_character_dna(
    connector: &Connector,
    character_id: &str,
    character_name: &str,
    card_description: &str,
    worldbook_excerpt: &str,
    avatar_ref: Option<ImageRef>,
    cancel: watch::Receiver<bool>,
) -> Result<CharacterDnaEntry, String> {
    let sys = "Extract a rich, high-precision character visual DNA sheet for consistent AI illustration.\n\
               Separate immutable appearance traits (`permanent_tags`) from changeable outfits (`outfits`).\n\
               If a character portrait image is attached, carefully observe BOTH the portrait and the text (hair exact color/gradient/length/bangs/braids/hair ornaments, eye exact color/shape/highlights, facial proportions, age impression, build, skin tone, signature accessories like bells/ribbons/moles/ears/wings) and synthesize them.\n\
               Output clean, concrete English visual descriptors ONLY (no Chinese text inside tags, no temporary poses/backgrounds/emotions like crying or smiling).\n\
               Make `permanent_tags` detailed and specific (15–30 concrete descriptors) so even text-only image generators closely reproduce the character.\n\
               Return ONLY strict JSON:\n\
               {\"name\":\"...\",\"aliases\":[],\"permanent_tags\":\"...\",\"outfits\":[{\"name\":\"日常\",\"tags\":\"...\"}]}";
    let mut user = String::new();
    if !character_name.trim().is_empty() {
        user.push_str(&format!("Character Name: {}\n", character_name.trim()));
    }
    if !card_description.trim().is_empty() {
        user.push_str("\nCard Description:\n");
        user.push_str(card_description.trim());
    }
    if !worldbook_excerpt.trim().is_empty() {
        user.push_str("\n\nRelated Worldbook Excerpts:\n");
        user.push_str(worldbook_excerpt.trim());
    }
    if avatar_ref.is_some() {
        user.push_str("\n\n[Attached: Official character card portrait — use it together with the text to capture fine visual features accurately.]");
    }
    if user.trim().is_empty() {
        user.push_str("Extract visual DNA from the attached portrait.");
    }

    let raw = if let Some(img) = avatar_ref {
        match call_connector_with_images(
            connector,
            sys,
            &user,
            vec![img],
            0.25,
            1800,
            cancel.clone(),
        )
        .await
        {
            Ok(text) => text,
            Err(vision_err) => {
                // 不锁死：若当前副 API 模型不支持视觉多模态输入，自动回退纯文本提炼
                tracing::warn!(
                    error = %vision_err,
                    "图文双读提炼 DNA 失败，自动回退纯文本提炼"
                );
                call_connector_text(connector, sys, &user, 0.25, 1800, cancel).await?
            }
        }
    } else {
        call_connector_text(connector, sys, &user, 0.25, 1800, cancel).await?
    };
    #[derive(Deserialize)]
    struct DnaDraft {
        #[serde(default)]
        name: String,
        #[serde(default)]
        aliases: Vec<String>,
        #[serde(default)]
        permanent_tags: String,
        #[serde(default)]
        outfits: Vec<CharacterOutfit>,
    }
    let draft = parse_json_object::<DnaDraft>(&raw)?;
    let name = if draft.name.trim().is_empty() {
        character_name.to_string()
    } else {
        draft.name.trim().to_string()
    };
    let active_outfit = draft
        .outfits
        .first()
        .map(|o| o.name.clone())
        .unwrap_or_default();
    Ok(CharacterDnaEntry {
        id: uuid::Uuid::new_v4().to_string(),
        name,
        aliases: draft.aliases,
        character_id: character_id.to_string(),
        permanent_tags: draft.permanent_tags.trim().to_string(),
        outfits: draft.outfits,
        active_outfit,
    })
}

/// Milestone C：ComfyUI 工作流节点绑定分析（启发式静态分析 + 可选副 API 智能校验，产出 Diff 预览）。
pub async fn bind_comfy_workflow(
    connector: Option<&Connector>,
    workflow_json: &str,
    cancel: watch::Receiver<bool>,
) -> Result<ComfyBindingProposal, String> {
    let graph: Value = serde_json::from_str(workflow_json)
        .map_err(|e| format!("不是有效的 ComfyUI API Format JSON: {e}"))?;
    let nodes = graph
        .as_object()
        .ok_or_else(|| "ComfyUI 工作流顶层必须是节点对象".to_string())?;

    let mut bindings = heuristic_bind_comfy(nodes);
    let mut used_llm = false;

    // 若提供副 API 连接器且工作流包含复杂节点，请副 API 辅助辨认正/负向节点
    if let Some(conn) = connector {
        let mut summary_lines = Vec::new();
        for (id, node) in nodes {
            let class_type = node
                .get("class_type")
                .and_then(|v| v.as_str())
                .unwrap_or("Unknown");
            let title = node
                .pointer("/_meta/title")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let inputs_keys: Vec<&str> = node
                .get("inputs")
                .and_then(|v| v.as_object())
                .map(|m| m.keys().map(String::as_str).collect())
                .unwrap_or_default();
            summary_lines.push(format!(
                "node {id}: class={class_type}, title=\"{title}\", inputs={inputs_keys:?}"
            ));
        }
        let sys = "Inspect this ComfyUI API workflow node summary and identify node IDs and input field names.\n\
                   Return ONLY JSON with optional string keys: positive_node, positive_field, negative_node, negative_field, \
                   width_node, width_field, height_node, height_field, seed_node, seed_field, steps_node, steps_field, cfg_node, cfg_field, \
                   image_node, image_field, mask_node, mask_field, denoise_node, denoise_field.";
        if let Ok(raw) =
            call_connector_text(conn, sys, &summary_lines.join("\n"), 0.1, 700, cancel).await
        {
            if let Ok(llm_bindings) = parse_json_object::<ComfyNodeBindings>(&raw) {
                merge_non_empty_bindings(&mut bindings, llm_bindings, nodes);
                used_llm = true;
            }
        }
    }

    let diff = build_binding_diff(nodes, &bindings);
    Ok(ComfyBindingProposal {
        bindings,
        diff,
        used_llm,
    })
}

pub fn heuristic_bind_comfy(nodes: &serde_json::Map<String, Value>) -> ComfyNodeBindings {
    let mut b = ComfyNodeBindings::default();
    let mut clip_text_nodes: Vec<(String, String, String)> = Vec::new();

    for (id, node) in nodes {
        let class = node
            .get("class_type")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let title = node
            .pointer("/_meta/title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let Some(inputs) = node.get("inputs").and_then(|v| v.as_object()) else {
            continue;
        };

        if class.contains("CLIPTextEncode") || class.contains("Prompt") {
            let field = if inputs.contains_key("text") {
                "text"
            } else if inputs.contains_key("prompt") {
                "prompt"
            } else {
                ""
            };
            if !field.is_empty() {
                clip_text_nodes.push((id.clone(), title.clone(), field.to_string()));
            }
        }

        if (class.contains("EmptyLatent") || class.contains("EmptySD3Latent"))
            && inputs.contains_key("width")
            && inputs.contains_key("height")
        {
            b.width_node = id.clone();
            b.width_field = "width".to_string();
            b.height_node = id.clone();
            b.height_field = "height".to_string();
        }

        if class.contains("KSampler") || class.contains("SamplerCustom") {
            if inputs.contains_key("seed") {
                b.seed_node = id.clone();
                b.seed_field = "seed".to_string();
            } else if inputs.contains_key("noise_seed") {
                b.seed_node = id.clone();
                b.seed_field = "noise_seed".to_string();
            }
            if inputs.contains_key("steps") {
                b.steps_node = id.clone();
                b.steps_field = "steps".to_string();
            }
            if inputs.contains_key("cfg") {
                b.cfg_node = id.clone();
                b.cfg_field = "cfg".to_string();
            }
            if inputs.contains_key("denoise") {
                b.denoise_node = id.clone();
                b.denoise_field = "denoise".to_string();
            }
            // 从 KSampler.inputs.positive / negative 反向追踪精确节点 ID
            if let Some(pos_ref) = inputs
                .get("positive")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|x| x.as_str())
            {
                b.positive_node = pos_ref.to_string();
                b.positive_field = "text".to_string();
            }
            if let Some(neg_ref) = inputs
                .get("negative")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
                .and_then(|x| x.as_str())
            {
                b.negative_node = neg_ref.to_string();
                b.negative_field = "text".to_string();
            }
        }

        if class == "LoadImage" && inputs.contains_key("image") {
            if title.contains("mask") {
                b.mask_node = id.clone();
                b.mask_field = "image".to_string();
            } else if b.image_node.is_empty() {
                b.image_node = id.clone();
                b.image_field = "image".to_string();
            }
        }
    }

    // 兜底匹配 CLIPTextEncode 正/负向
    if b.positive_node.is_empty() || b.negative_node.is_empty() {
        for (id, title, field) in &clip_text_nodes {
            if (title.contains("neg") || title.contains("负")) && b.negative_node.is_empty() {
                b.negative_node = id.clone();
                b.negative_field = field.clone();
            } else if b.positive_node.is_empty() {
                b.positive_node = id.clone();
                b.positive_field = field.clone();
            } else if b.negative_node.is_empty() && b.positive_node != *id {
                b.negative_node = id.clone();
                b.negative_field = field.clone();
            }
        }
    }
    b
}

fn merge_non_empty_bindings(
    dst: &mut ComfyNodeBindings,
    src: ComfyNodeBindings,
    nodes: &serde_json::Map<String, Value>,
) {
    let valid = |nid: &str| !nid.trim().is_empty() && nodes.contains_key(nid.trim());
    if valid(&src.positive_node) {
        dst.positive_node = src.positive_node;
        if !src.positive_field.is_empty() {
            dst.positive_field = src.positive_field;
        }
    }
    if valid(&src.negative_node) {
        dst.negative_node = src.negative_node;
        if !src.negative_field.is_empty() {
            dst.negative_field = src.negative_field;
        }
    }
    if valid(&src.width_node) {
        dst.width_node = src.width_node;
        if !src.width_field.is_empty() {
            dst.width_field = src.width_field;
        }
    }
    if valid(&src.height_node) {
        dst.height_node = src.height_node;
        if !src.height_field.is_empty() {
            dst.height_field = src.height_field;
        }
    }
    if valid(&src.seed_node) {
        dst.seed_node = src.seed_node;
        if !src.seed_field.is_empty() {
            dst.seed_field = src.seed_field;
        }
    }
    if valid(&src.steps_node) {
        dst.steps_node = src.steps_node;
        if !src.steps_field.is_empty() {
            dst.steps_field = src.steps_field;
        }
    }
    if valid(&src.cfg_node) {
        dst.cfg_node = src.cfg_node;
        if !src.cfg_field.is_empty() {
            dst.cfg_field = src.cfg_field;
        }
    }
    if valid(&src.image_node) {
        dst.image_node = src.image_node;
        if !src.image_field.is_empty() {
            dst.image_field = src.image_field;
        }
    }
    if valid(&src.mask_node) {
        dst.mask_node = src.mask_node;
        if !src.mask_field.is_empty() {
            dst.mask_field = src.mask_field;
        }
    }
    if valid(&src.denoise_node) {
        dst.denoise_node = src.denoise_node;
        if !src.denoise_field.is_empty() {
            dst.denoise_field = src.denoise_field;
        }
    }
}

fn build_binding_diff(
    nodes: &serde_json::Map<String, Value>,
    b: &ComfyNodeBindings,
) -> Vec<ComfyBindingDiffItem> {
    let entries = [
        ("正向提示词", &b.positive_node, &b.positive_field),
        ("负向提示词", &b.negative_node, &b.negative_field),
        ("宽度 Width", &b.width_node, &b.width_field),
        ("高度 Height", &b.height_node, &b.height_field),
        ("随机种子 Seed", &b.seed_node, &b.seed_field),
        ("采样步数 Steps", &b.steps_node, &b.steps_field),
        ("引导系数 CFG", &b.cfg_node, &b.cfg_field),
        ("重绘原图 Image", &b.image_node, &b.image_field),
        ("重绘蒙版 Mask", &b.mask_node, &b.mask_field),
        ("去噪强度 Denoise", &b.denoise_node, &b.denoise_field),
    ];
    let mut out = Vec::new();
    for (role, nid, field) in entries {
        if nid.trim().is_empty() {
            continue;
        }
        let Some(node) = nodes.get(nid.trim()) else {
            continue;
        };
        let class_type = node
            .get("class_type")
            .and_then(|v| v.as_str())
            .unwrap_or("Unknown")
            .to_string();
        let preview = node
            .pointer(&format!("/inputs/{}", field.trim()))
            .map(|v| {
                let s = v.to_string();
                s.chars().take(80).collect::<String>()
            })
            .unwrap_or_else(|| "(未设置)".to_string());
        out.push(ComfyBindingDiffItem {
            role: role.to_string(),
            node_id: nid.trim().to_string(),
            class_type,
            field: field.trim().to_string(),
            current_preview: preview,
        });
    }
    out
}

/// 吸收画风：从别人的提示词/画师串、PNG 内嵌元数据或任意参考作品图（多模态视觉）提纯出可复用的纯净画风预设。
pub async fn absorb_style(
    connector: &Connector,
    raw_prompt_or_meta: &str,
    image_ref: Option<ImageRef>,
    name_hint: &str,
    cancel: watch::Receiver<bool>,
) -> Result<StylePreset, String> {
    let sys = "You are a master anime & illustration style curator.\n\
        Given a reference artwork image and/or someone's raw prompt / PNG generation metadata, extract ONLY the reusable ART STYLE into a clean preset.\n\
        CRITICAL RULES:\n\
        1. Extract ONLY rendering medium, artist tags (preserve exact `@artist` or `by artist` / `artist:name` syntax if present in the metadata/prompt), lineart weight, coloring/shading technique, lighting mood, color palette tendencies, and modern quality tags (`masterpiece, best quality, very aesthetic, absurdres, newest`).\n\
        2. STRICTLY EXCLUDE any character-specific traits (hair color, eye color, gender, age, character name), clothing, accessories, facial expressions (NEVER include `expressive eyes`, `smile`, `closed eyes`, `blush`), poses, or specific scenery/props.\n\
        3. Keep `prefix` concise (8-18 comma-separated English tags) and `suffix` short (2-6 quality/texture tags) so it works cleanly across any future story scene without conflicting with the scene.\n\
        4. Return ONLY strict JSON:\n\
           {\"name\": \"简短中文画风名(<=12字)\", \"description\": \"一句话中文风格说明\", \"prefix\": \"...\", \"suffix\": \"...\", \"negative\": \"...\"}";

    let mut user_text = String::new();
    if !name_hint.trim().is_empty() {
        user_text.push_str(&format!("参考来源名称：{}\n", name_hint.trim()));
    }
    if !raw_prompt_or_meta.trim().is_empty() {
        user_text.push_str(
            "以下是原图的提示词 / PNG 元数据，请剥离人物/服装/剧情词，只提纯画师串与画风渲染词：\n",
        );
        user_text.push_str(raw_prompt_or_meta.trim());
    } else {
        user_text.push_str("请仔细观察附带参考图的线条、上色方式、笔触、光影质感与色彩倾向，反推出不含人物与剧情的纯净二次元/插画风格标签。");
    }

    let images = image_ref.into_iter().collect::<Vec<_>>();
    let raw =
        call_connector_with_images(connector, sys, &user_text, images, 0.3, 900, cancel).await?;
    let parsed: Value = parse_json_object(&raw)?;
    let prefix = parsed
        .get("prefix")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if prefix.is_empty() {
        return Err(
            "未能提炼出有效画风标签（若上传无元数据图片，请确认副 API 模型支持视觉识图）"
                .to_string(),
        );
    }
    let fallback_name = if name_hint.trim().is_empty() {
        "吸收的画风".to_string()
    } else {
        name_hint.trim().chars().take(14).collect()
    };
    let name = parsed
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or(fallback_name);
    let description = parsed
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("由参考图/提示词自动提纯")
        .trim()
        .to_string();
    let suffix = parsed
        .get("suffix")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let negative = parsed
        .get("negative")
        .and_then(|v| v.as_str())
        .unwrap_or("lowres, bad anatomy, bad hands, text, error, worst quality, low quality, jpeg artifacts, watermark, signature")
        .trim()
        .to_string();

    Ok(StylePreset {
        id: format!("style-{}", uuid::Uuid::new_v4().simple()),
        name,
        description,
        prefix,
        suffix,
        negative,
        aspect_override: String::new(),
    })
}

async fn call_connector_text(
    connector: &Connector,
    system_prompt: &str,
    user_prompt: &str,
    temperature: f64,
    max_tokens: u32,
    cancel: watch::Receiver<bool>,
) -> Result<String, String> {
    call_connector_with_images(
        connector,
        system_prompt,
        user_prompt,
        Vec::new(),
        temperature,
        max_tokens,
        cancel,
    )
    .await
}

async fn call_connector_with_images(
    connector: &Connector,
    system_prompt: &str,
    user_prompt: &str,
    images: Vec<ImageRef>,
    temperature: f64,
    max_tokens: u32,
    cancel: watch::Receiver<bool>,
) -> Result<String, String> {
    let messages = vec![
        LlmMessage {
            role: "system".to_string(),
            content: system_prompt.to_string(),
            reasoning_content: None,
            tool_calls: None,
            tool_call_id: None,
            images: Vec::new(),
        },
        LlmMessage {
            role: "user".to_string(),
            content: user_prompt.to_string(),
            reasoning_content: None,
            tool_calls: None,
            tool_call_id: None,
            images,
        },
    ];
    let params = GenerationParams {
        temperature,
        top_p: 0.95,
        max_tokens,
        stop: None,
        tools: Vec::new(),
        max_tool_rounds: None,
        tool_choice: crate::models::types::ToolChoice::None,
        connection_id: None,
        parallel_tool_calls: None,
        step_budget: None,
        semantic_guard: None,
        response_format: Some(crate::models::types::ResponseFormat::Json),
        focused_action: false,
        reasoning_effort: None,
    };
    let chunks = connector
        .generate(&messages, params, cancel)
        .await
        .map_err(|e| format!("副 API 调用失败: {e}"))?;

    let mut out = String::new();
    for chunk in chunks {
        if let LlmStreamChunk::Token(text) = chunk {
            out.push_str(&text);
        }
    }
    Ok(out)
}

fn parse_json_object<T: serde::de::DeserializeOwned>(raw: &str) -> Result<T, String> {
    let trimmed = raw.trim();
    // 兼容 ```json ... ``` 代码块包裹
    let candidate = if let Some(start) = trimmed.find('{') {
        if let Some(end) = trimmed.rfind('}') {
            &trimmed[start..=end]
        } else {
            trimmed
        }
    } else {
        trimmed
    };
    serde_json::from_str::<T>(candidate).map_err(|e| format!("解析副 API JSON 失败: {e}"))
}
