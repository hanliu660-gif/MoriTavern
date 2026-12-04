// 副 API 导演服务（复用 Kedai 既有 ConnectorPool，零重复配置 LLM）：
//   1. direct_scene: 阅读最近剧情 + 目标楼层/划词片段 + 角色外貌库 → 输出结构化出图方案
//   2. rewrite_prompt (Milestone B): 自然语言中文微调指令 → 精准改写正/负向提示词
//   3. extract_character_dna (Milestone B): 从角色卡与世界书一键提炼永久体征 + 多套服装
//   4. bind_comfy_workflow (Milestone C): 分析 ComfyUI API JSON，产出节点绑定建议与 Diff 预览
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::watch;

use crate::connectors::Connector;
use crate::models::types::{GenerationParams, LlmMessage, LlmStreamChunk};

use super::config::{
    CharacterDnaEntry, CharacterOutfit, ComfyNodeBindings, ImageProviderKind, PromptDirectorConfig,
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

/// 按模型名与引擎类型智能判断是否偏好 Danbooru Tag（覆盖中转站承载的二次元 SDXL/Illustrious/Anima 系模型）。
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
        "Output `prompt` as clean comma-separated English Danbooru/Booru tags ONLY (no prose sentences). Order: subject count (e.g. `1girl, solo`), camera framing (`medium shot` / `upper body` / `full body`), character hair/eyes/face from character sheet & DNA, exact outfit & accessories from text, pose & expression (strictly match closed/open eyes), lighting & background."
    } else {
        "Output `prompt` as vivid, focused English visual description: lead with camera framing and the primary character(s), then exact face/hair/eyes from character sheet, exact clothing/accessories/pose/expression from text, and ambient lighting & background."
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
             2. Faithfully combine the character sheet's core appearance (age/build, hair color/style/ornaments, eye color, art style) with EVERY concrete visual detail in the excerpt (exact pose, closed vs. open eyes, facial expression, outfit colors/layers, accessories like hairpins/tassels/ribbons/bells, barefoot vs. shoes, and lighting).\n\
             3. Framing & aspect ratio: prefer vertical portrait (`\"2:3\"` or `\"3:4\"`) with clear unobstructed framing of the character(s) for 1–2 character scenes; ONLY use `\"16:9\"` or `\"3:2\"` for sweeping landscapes or wide panoramic multi-character scenes.\n\
             4. If known DNA entries exist, you may reference them with `@角色名` or `@角色名#服装名`.\n\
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

    let raw = call_connector_text(connector, &sys, &user_payload, 0.4, 900, cancel).await?;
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

/// Milestone B：从角色卡描述与绑定世界书一键提炼结构化角色外貌 DNA（永久体征 + 多套服装）。
pub async fn extract_character_dna(
    connector: &Connector,
    character_id: &str,
    character_name: &str,
    card_description: &str,
    worldbook_excerpt: &str,
    cancel: watch::Receiver<bool>,
) -> Result<CharacterDnaEntry, String> {
    let sys = "Extract a structured character visual DNA sheet for consistent AI illustration.\n\
               Separate immutable body/facial features (`permanent_tags`) from changeable outfits (`outfits`).\n\
               Use clean English visual tags (hair color/style, eye color, build, distinctive accessories).\n\
               Return ONLY strict JSON:\n\
               {\"name\":\"...\",\"aliases\":[],\"permanent_tags\":\"...\",\"outfits\":[{\"name\":\"日常\",\"tags\":\"...\"}]}";
    let mut user = format!("Character Name: {character_name}\n\nCard Description:\n{card_description}");
    if !worldbook_excerpt.trim().is_empty() {
        user.push_str("\n\nRelated Worldbook Excerpts:\n");
        user.push_str(worldbook_excerpt);
    }

    let raw = call_connector_text(connector, sys, &user, 0.25, 1000, cancel).await?;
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
        if let Ok(raw) = call_connector_text(conn, sys, &summary_lines.join("\n"), 0.1, 700, cancel).await {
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

async fn call_connector_text(
    connector: &Connector,
    system_prompt: &str,
    user_prompt: &str,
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
            images: Vec::new(),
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
