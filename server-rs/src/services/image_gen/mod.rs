// Kedai 全栈生图核心服务（Milestone A + B + C 统一架构）。
//
// 职责：
//   - 管理 DATA_DIR/image_gen.json 配置（API Key 经 secret_store 加密）
//   - 并发限流 + 运行中任务取消通道
//   - 编排副 API 析图 / 标签解析 / SFW-NSFW 路由 / 画风与 @角色 DNA 拼装 / 五大引擎出图 / 落盘挂载消息 extra
//   - 全会话画廊检索 + 纸质书页式图文 HTML 导出
//   - 角色外貌 DNA 一键提炼 + AI 自然语言改图重写 + ComfyUI PNG/JSON 节点智能绑定 + Inpaint
pub mod config;
pub mod gallery;
pub mod nai_advanced;
pub mod prompt_director;
pub mod providers;
pub mod route_policy;
pub mod tags;
pub mod zip_extract;

#[cfg(test)]
mod tests;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::{watch, Semaphore};

use crate::connectors::Connector;
use crate::models::db::now_iso;
use crate::models::types::ImageRef;
use crate::services::image_service::ImageService;
use crate::services::session_service::SessionService;

use config::{
    CharacterDnaEntry, GeneratedImageItem, GeneratedImageSlot, ImageGenConfig, ImageGenProfile,
    ImageProviderKind, NaiReferenceItem, NaiVibeItem,
};
use nai_advanced::{estimate_anlas, AnlasEstimate};
use prompt_director::{ComfyBindingProposal, DirectedScene};
use providers::{dimensions_for_profile, dispatch_generate, random_seed, GenerateRequest};
use route_policy::decide_profile;
use tags::{compose_final_prompt, extract_inline_tags, strip_image_tags_for_context};

pub struct ImageGenService {
    data_dir: PathBuf,
    config: Mutex<ImageGenConfig>,
    images: Arc<ImageService>,
    sessions: Arc<SessionService>,
    semaphore: Mutex<Arc<Semaphore>>,
    jobs: Mutex<HashMap<String, watch::Sender<bool>>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GenerateMessageInput {
    pub session_id: String,
    pub message_id: i64,
    #[serde(default)] pub slot_id: Option<String>,
    #[serde(default)] pub swipe_index: Option<usize>,
    #[serde(default)] pub anchor_text: Option<String>,
    #[serde(default)] pub prompt_override: Option<String>,
    #[serde(default)] pub negative_override: Option<String>,
    #[serde(default)] pub caption_override: Option<String>,
    #[serde(default)] pub aspect_override: Option<String>,
    #[serde(default)] pub profile_id_override: Option<String>,
    #[serde(default)] pub style_id_override: Option<String>,
    #[serde(default)] pub seed_override: Option<u64>,
    #[serde(default)] pub position: Option<String>,
    #[serde(default)] pub confirmed_spend: bool,
    #[serde(default)] pub job_id: Option<String>,
    /// 由路由层注入的当前角色卡与绑定世界书外观摘录（内部字段，不从外部反序列化）
    #[serde(default, skip_deserializing)] pub character_context: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DirectGenerateInput {
    pub prompt: String,
    #[serde(default)] pub negative_prompt: String,
    #[serde(default)] pub aspect: String,
    #[serde(default)] pub profile_id: Option<String>,
    #[serde(default)] pub style_id: Option<String>,
    #[serde(default)] pub seed: Option<u64>,
    #[serde(default)] pub caption: Option<String>,
    #[serde(default)] pub confirmed_spend: bool,
    #[serde(default)] pub job_id: Option<String>,
    /// 试画时可选临时忽略已启用的全局参考图（便于单独验证纯文生图）
    #[serde(default)] pub ignore_references: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct InpaintInput {
    pub session_id: String,
    pub message_id: i64,
    pub slot_id: String,
    pub source_image_id: String,
    pub mask_base64: String,
    pub prompt: String,
    #[serde(default)] pub negative_prompt: String,
    #[serde(default)] pub denoising_strength: Option<f32>,
    #[serde(default)] pub profile_id: Option<String>,
    #[serde(default)] pub seed: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GenerateResult {
    pub job_id: String,
    pub slot_id: String,
    pub item: GeneratedImageItem,
    pub slots: Vec<GeneratedImageSlot>,
    pub routed_by_policy: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct DirectGenerateResult {
    pub job_id: String,
    pub item: GeneratedImageItem,
    pub image_ref: ImageRef,
}

pub use gallery::GalleryEntry;

impl ImageGenService {
    pub fn new(
        data_dir: PathBuf,
        images: Arc<ImageService>,
        sessions: Arc<SessionService>,
    ) -> Self {
        let cfg = ImageGenConfig::load(&data_dir);
        let permits = cfg.display.max_concurrency.max(1);
        Self {
            data_dir,
            config: Mutex::new(cfg),
            images,
            sessions,
            semaphore: Mutex::new(Arc::new(Semaphore::new(permits))),
            jobs: Mutex::new(HashMap::new()),
        }
    }

    pub fn get_config(&self) -> ImageGenConfig {
        self.config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn get_public_config(&self) -> ImageGenConfig {
        self.get_config().to_public_view()
    }

    pub fn update_config(&self, incoming: ImageGenConfig) -> Result<ImageGenConfig, String> {
        let mut guard = self.config.lock().unwrap_or_else(|e| e.into_inner());
        let merged = ImageGenConfig::merge_from_client(incoming, &guard);
        merged.save(&self.data_dir)?;
        let permits = merged.display.max_concurrency.max(1);
        *guard = merged.clone();
        drop(guard);
        *self.semaphore.lock().unwrap_or_else(|e| e.into_inner()) =
            Arc::new(Semaphore::new(permits));
        Ok(merged.to_public_view())
    }

    /// 供主聊天上下文组装路径调用：剥离历史消息里的社区内联生图标签。
    pub fn strip_tags_for_history(&self, text: &str) -> String {
        let cfg = self.get_config();
        if !cfg.enabled {
            return text.to_string();
        }
        strip_image_tags_for_context(text, &cfg.tag_rules)
    }

    pub fn is_enabled(&self) -> bool {
        self.get_config().enabled
    }

    pub fn cancel_job(&self, job_id: &str) -> bool {
        let guard = self.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(tx) = guard.get(job_id) {
            let _ = tx.send(true);
            return true;
        }
        false
    }

    fn register_job(&self, job_id: &str) -> watch::Receiver<bool> {
        let (tx, rx) = watch::channel(false);
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(job_id.to_string(), tx);
        rx
    }

    fn finish_job(&self, job_id: &str) {
        self.jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(job_id);
    }

    fn current_semaphore(&self) -> Arc<Semaphore> {
        self.semaphore
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 估算本次 NovelAI 请求的 Anlas 消耗（供前端弹窗或生成前闸门调用）。
    pub fn estimate_spend(
        &self,
        profile: &ImageGenProfile,
        width: u32,
        height: u32,
    ) -> AnlasEstimate {
        if profile.provider != ImageProviderKind::Novelai {
            return AnlasEstimate {
                estimated_anlas: 0,
                requires_confirmation: false,
                reasons: Vec::new(),
            };
        }
        let cfg = self.get_config();
        let active_vibes = active_vibe_items(&cfg).len();
        let active_refs = cfg.nai_references.iter().filter(|r| r.enabled && !r.image_id.is_empty()).count();
        estimate_anlas(
            profile,
            width,
            height,
            active_vibes,
            active_refs,
            cfg.display.confirm_anlas_spend,
        )
    }

    /// 探测指定 Profile 的后端连通性与元数据。
    pub async fn probe_profile(&self, profile_id: &str) -> Result<Value, String> {
        let cfg = self.get_config();
        let profile = cfg
            .profile_by_id(profile_id)
            .cloned()
            .ok_or_else(|| format!("未找到生图配置: {profile_id}"))?;
        providers::probe_provider(&profile).await
    }

    /// 直接出图（供 /img、Agent generate_image 工具、设置工作台「一键试画」共用）。
    pub async fn generate_direct(
        &self,
        input: DirectGenerateInput,
    ) -> Result<DirectGenerateResult, String> {
        let cfg = self.get_config();
        let prompt_trimmed = input.prompt.trim();
        if prompt_trimmed.is_empty() {
            return Err("生图提示词不能为空".to_string());
        }

        let (profile, decision) = decide_profile(
            &cfg,
            input.profile_id.as_deref(),
            None,
            prompt_trimmed,
        )?;

        let style = input
            .style_id
            .as_deref()
            .and_then(|sid| cfg.style_presets.iter().find(|s| s.id == sid))
            .or_else(|| cfg.active_style());

        let (final_prompt, final_neg) =
            compose_final_prompt(prompt_trimmed, &input.negative_prompt, style, &cfg.character_dna, None);

        let aspect = if !input.aspect.trim().is_empty() {
            input.aspect.trim().to_string()
        } else if let Some(st) = style.filter(|s| !s.aspect_override.trim().is_empty()) {
            st.aspect_override.clone()
        } else {
            cfg.display.default_aspect.clone()
        };
        let (width, height) = dimensions_for_profile(&aspect, &profile);

        let spend = self.estimate_spend(&profile, width, height);
        if spend.requires_confirmation && !input.confirmed_spend {
            return Err(format!(
                "ANLAS_CONFIRM_REQUIRED:{}|{}",
                spend.estimated_anlas,
                spend.reasons.join("；")
            ));
        }

        let job_id = input
            .job_id
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let cancel_rx = self.register_job(&job_id);
        let sem = self.current_semaphore();
        let _permit = sem
            .acquire_owned()
            .await
            .map_err(|_| "生图并发队列已关闭".to_string())?;

        let started = Instant::now();
        let req = self.build_generate_request(
            &cfg,
            &profile,
            final_prompt.clone(),
            final_neg.clone(),
            width,
            height,
            aspect.clone(),
            input.seed.unwrap_or_else(random_seed),
            None,
            None,
            None,
            input.ignore_references,
        )?;

        let out_res = dispatch_generate(&profile, &req, &cfg.display, cancel_rx).await;
        self.finish_job(&job_id);
        let out = out_res?;

        let image_ref = self
            .images
            .save("generated", &out.mime, &out.bytes)?;

        let item = GeneratedImageItem {
            id: image_ref.id.clone(),
            mime: out.mime,
            width: out.width,
            height: out.height,
            aspect,
            prompt: final_prompt,
            negative_prompt: final_neg,
            raw_scene: Some(prompt_trimmed.to_string()),
            caption: input.caption.filter(|s| !s.trim().is_empty()),
            provider: out.provider_label,
            model: out.model_used,
            seed: out.seed,
            rating: Some(decision.rating),
            elapsed_ms: started.elapsed().as_millis() as u64,
            created_at: now_iso(),
        };

        Ok(DirectGenerateResult {
            job_id,
            item,
            image_ref,
        })
    }

    /// 为指定会话消息生成插画（支持副 API 析图、社区标签提取、划词生图、改词重绘、Swipe 分支绑定）。
    pub async fn generate_for_message(
        &self,
        input: GenerateMessageInput,
        director_connector: Option<Connector>,
    ) -> Result<GenerateResult, String> {
        let cfg = self.get_config();
        let msg = self
            .sessions
            .get_message(&input.session_id, input.message_id)
            .ok_or_else(|| "未找到目标消息".to_string())?;
        let session = self.sessions.get(&input.session_id);
        let char_id = session.as_ref().map(|s| s.character_id.as_str());

        let job_id = input
            .job_id
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let cancel_rx = self.register_job(&job_id);

        let res = self
            .generate_for_message_inner(
                &cfg,
                &input,
                &msg,
                char_id,
                director_connector,
                job_id.clone(),
                cancel_rx,
            )
            .await;
        self.finish_job(&job_id);
        res
    }

    #[allow(clippy::too_many_arguments)]
    async fn generate_for_message_inner(
        &self,
        cfg: &ImageGenConfig,
        input: &GenerateMessageInput,
        msg: &crate::models::types::MessageRecord,
        char_id: Option<&str>,
        director_connector: Option<Connector>,
        job_id: String,
        cancel_rx: watch::Receiver<bool>,
    ) -> Result<GenerateResult, String> {
        let target_text = input
            .anchor_text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(msg.content.as_str());

        // 1. 决定提示词来源：手动覆盖 > 内联标签 > 副 API 析图 > 原文摘录
        let base_profile = cfg
            .profile_by_id(input.profile_id_override.as_deref().unwrap_or(""))
            .or_else(|| cfg.active_profile());
        let base_profile_kind = base_profile
            .map(|p| p.provider.clone())
            .unwrap_or_default();
        let base_model_name = base_profile
            .map(|p| p.model.as_str())
            .unwrap_or("");

        let (raw_prompt, raw_neg, directed_aspect, directed_caption, directed_rating) =
            if let Some(p_ov) = input.prompt_override.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                (
                    p_ov.to_string(),
                    input.negative_override.clone().unwrap_or_default(),
                    input.aspect_override.clone().unwrap_or_default(),
                    input.caption_override.clone(),
                    None,
                )
            } else {
                let inline_tags = extract_inline_tags(target_text, &cfg.tag_rules);
                if let Some(first_tag) = inline_tags.first() {
                    let resolved = first_tag.resolve_prompt(
                        &base_profile_kind,
                        &cfg.director.target_dialect,
                    );
                    (
                        resolved,
                        first_tag.negative.clone(),
                        input.aspect_override.clone().unwrap_or_default(),
                        input.caption_override.clone().or_else(|| {
                            Some(first_tag.description.chars().take(18).collect())
                        }),
                        None,
                    )
                } else if cfg.director.enabled {
                    if let Some(conn) = director_connector {
                        let recent = self.collect_recent_context(&input.session_id, input.message_id);
                        let dna_summary = summarize_dna_for_director(&cfg.character_dna, char_id);
                        let char_sheet = input.character_context.as_deref().unwrap_or("");
                        let directed: DirectedScene = prompt_director::direct_scene(
                            &conn,
                            &cfg.director,
                            &base_profile_kind,
                            base_model_name,
                            &recent,
                            target_text,
                            &dna_summary,
                            char_sheet,
                            cancel_rx.clone(),
                        )
                        .await?;
                        (
                            directed.prompt,
                            directed.negative_prompt,
                            if input.aspect_override.as_deref().is_some_and(|s| !s.trim().is_empty()) {
                                input.aspect_override.clone().unwrap_or_default()
                            } else {
                                directed.aspect
                            },
                            input
                                .caption_override
                                .clone()
                                .or_else(|| (!directed.caption.is_empty()).then_some(directed.caption)),
                            Some(directed.rating),
                        )
                    } else {
                        (
                            target_text.chars().take(480).collect(),
                            String::new(),
                            input.aspect_override.clone().unwrap_or_default(),
                            input.caption_override.clone(),
                            None,
                        )
                    }
                } else {
                    (
                        target_text.chars().take(480).collect(),
                        String::new(),
                        input.aspect_override.clone().unwrap_or_default(),
                        input.caption_override.clone(),
                        None,
                    )
                }
            };

        // 2. 智能分流路由（SFW/NSFW）
        let combined_for_rating = format!("{target_text}\n{raw_prompt}");
        let (profile, decision) = decide_profile(
            cfg,
            input.profile_id_override.as_deref(),
            directed_rating.as_deref(),
            &combined_for_rating,
        )?;

        // 3. 拼装画风 + @角色 DNA
        let style = input
            .style_id_override
            .as_deref()
            .and_then(|sid| cfg.style_presets.iter().find(|s| s.id == sid))
            .or_else(|| cfg.active_style());
        let (final_prompt, final_neg) = compose_final_prompt(
            &raw_prompt,
            &raw_neg,
            style,
            &cfg.character_dna,
            char_id,
        );

        let aspect = if !directed_aspect.trim().is_empty() {
            directed_aspect.trim().to_string()
        } else if let Some(st) = style.filter(|s| !s.aspect_override.trim().is_empty()) {
            st.aspect_override.clone()
        } else {
            cfg.display.default_aspect.clone()
        };
        let (width, height) = dimensions_for_profile(&aspect, &profile);

        let spend = self.estimate_spend(&profile, width, height);
        if spend.requires_confirmation && !input.confirmed_spend {
            return Err(format!(
                "ANLAS_CONFIRM_REQUIRED:{}|{}",
                spend.estimated_anlas,
                spend.reasons.join("；")
            ));
        }

        // 4. 获取并发槽位并调用生图后端
        let sem = self.current_semaphore();
        let _permit = sem
            .acquire_owned()
            .await
            .map_err(|_| "生图并发队列已关闭".to_string())?;

        let started = Instant::now();
        let req = self.build_generate_request(
            cfg,
            &profile,
            final_prompt.clone(),
            final_neg.clone(),
            width,
            height,
            aspect.clone(),
            input.seed_override.unwrap_or_else(random_seed),
            None,
            None,
            None,
            false,
        )?;

        let out = dispatch_generate(&profile, &req, &cfg.display, cancel_rx).await?;
        let saved = self.images.save("illust", &out.mime, &out.bytes)?;

        let item = GeneratedImageItem {
            id: saved.id,
            mime: out.mime,
            width: out.width,
            height: out.height,
            aspect,
            prompt: final_prompt,
            negative_prompt: final_neg,
            raw_scene: Some(target_text.chars().take(240).collect()),
            caption: directed_caption,
            provider: out.provider_label,
            model: out.model_used,
            seed: out.seed,
            rating: Some(decision.rating),
            elapsed_ms: started.elapsed().as_millis() as u64,
            created_at: now_iso(),
        };

        // 5. 原子合并至消息 extra.generated_images（严格绑定当前 swipe_index）
        let swipe_index = input.swipe_index.unwrap_or_else(|| current_swipe_index(&msg.extra));
        let slot_id = input
            .slot_id
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        let position = input
            .position
            .clone()
            .filter(|s| matches!(s.as_str(), "inline" | "bottom"))
            .unwrap_or_else(|| cfg.display.layout.clone());

        let slots = self.append_item_to_message(
            &input.session_id,
            input.message_id,
            &slot_id,
            swipe_index,
            input.anchor_text.clone(),
            position,
            item.clone(),
        )?;

        Ok(GenerateResult {
            job_id,
            slot_id,
            item,
            slots,
            routed_by_policy: decision.routed_by_policy,
        })
    }

    /// Milestone C：SD WebUI / ComfyUI 局部涂抹重绘（Inpaint），成图追加至原槽位新版本。
    pub async fn inpaint_slot(&self, input: InpaintInput) -> Result<GenerateResult, String> {
        let cfg = self.get_config();
        let profile = cfg
            .profile_by_id(input.profile_id.as_deref().unwrap_or(""))
            .cloned()
            .ok_or_else(|| "未找到生图配置".to_string())?;
        if !matches!(
            profile.provider,
            ImageProviderKind::SdWebui | ImageProviderKind::Comfyui
        ) {
            return Err("局部涂抹重绘 (Inpaint) 仅支持 SD WebUI / Forge 与 ComfyUI 引擎".to_string());
        }

        let src_path = self
            .images
            .file_path(&input.source_image_id)
            .ok_or_else(|| "非法源图像文件名".to_string())?;
        let init_bytes = std::fs::read(&src_path).map_err(|e| format!("读取原图失败: {e}"))?;

        let clean_mask = input
            .mask_base64
            .split_once(',')
            .map(|(_, rhs)| rhs)
            .unwrap_or(&input.mask_base64);
        let mask_bytes = base64::engine::general_purpose::STANDARD
            .decode(clean_mask.trim())
            .map_err(|e| format!("蒙版 PNG base64 解码失败: {e}"))?;

        let job_id = uuid::Uuid::new_v4().to_string();
        let cancel_rx = self.register_job(&job_id);
        let sem = self.current_semaphore();
        let _permit = sem
            .acquire_owned()
            .await
            .map_err(|_| "生图并发队列已关闭".to_string())?;

        let started = Instant::now();
        let req = self.build_generate_request(
            &cfg,
            &profile,
            input.prompt.clone(),
            input.negative_prompt.clone(),
            profile.width,
            profile.height,
            cfg.display.default_aspect.clone(),
            input.seed.unwrap_or_else(random_seed),
            Some(init_bytes),
            Some(mask_bytes),
            Some(input.denoising_strength.unwrap_or(0.65)),
            false,
        )?;

        let out_res = dispatch_generate(&profile, &req, &cfg.display, cancel_rx).await;
        self.finish_job(&job_id);
        let out = out_res?;

        let saved = self.images.save("inpaint", &out.mime, &out.bytes)?;
        let item = GeneratedImageItem {
            id: saved.id,
            mime: out.mime,
            width: out.width,
            height: out.height,
            aspect: cfg.display.default_aspect.clone(),
            prompt: input.prompt,
            negative_prompt: input.negative_prompt,
            raw_scene: Some("局部重绘 (Inpaint)".to_string()),
            caption: Some("局部重绘版本".to_string()),
            provider: out.provider_label,
            model: out.model_used,
            seed: out.seed,
            rating: Some("sfw".to_string()),
            elapsed_ms: started.elapsed().as_millis() as u64,
            created_at: now_iso(),
        };

        let msg = self
            .sessions
            .get_message(&input.session_id, input.message_id)
            .ok_or_else(|| "未找到目标消息".to_string())?;
        let swipe_index = current_swipe_index(&msg.extra);
        let slots = self.append_item_to_message(
            &input.session_id,
            input.message_id,
            &input.slot_id,
            swipe_index,
            None,
            cfg.display.layout.clone(),
            item.clone(),
        )?;

        Ok(GenerateResult {
            job_id,
            slot_id: input.slot_id,
            item,
            slots,
            routed_by_policy: false,
        })
    }

    /// 切换槽位当前激活版本，或删除单张版本 / 整个槽位。
    pub fn mutate_slot(
        &self,
        session_id: &str,
        message_id: i64,
        slot_id: &str,
        action: &str,
        index: Option<usize>,
    ) -> Result<Vec<GeneratedImageSlot>, String> {
        let msg = self
            .sessions
            .get_message(session_id, message_id)
            .ok_or_else(|| "未找到目标消息".to_string())?;
        let mut slots = read_slots_from_extra(&msg.extra);

        match action {
            "select" => {
                if let Some(slot) = slots.iter_mut().find(|s| s.slot_id == slot_id) {
                    if let Some(i) = index {
                        if i < slot.items.len() {
                            slot.active_index = i;
                        }
                    }
                }
            }
            "delete_item" => {
                if let Some(slot) = slots.iter_mut().find(|s| s.slot_id == slot_id) {
                    let target_idx = index.unwrap_or(slot.active_index);
                    if target_idx < slot.items.len() {
                        slot.items.remove(target_idx);
                        if slot.active_index >= slot.items.len() && !slot.items.is_empty() {
                            slot.active_index = slot.items.len() - 1;
                        }
                    }
                }
                slots.retain(|s| !s.items.is_empty());
            }
            "delete_slot" => {
                slots.retain(|s| s.slot_id != slot_id);
            }
            other => return Err(format!("不支持的槽位操作: {other}")),
        }

        self.sessions
            .merge_message_extra(session_id, message_id, json!({ "generated_images": slots }))
            .ok_or_else(|| "更新消息插画数据失败".to_string())?;
        Ok(slots)
    }

    /// Milestone B：全会话艺术画廊聚合检索（支持按 session_id / character_id / rating 筛选）。
    pub fn list_gallery(
        &self,
        session_id: Option<&str>,
        character_id: Option<&str>,
        rating: Option<&str>,
        limit: usize,
    ) -> Vec<GalleryEntry> {
        gallery::list_gallery(&self.sessions, session_id, character_id, rating, limit)
    }

    /// Milestone B：将当前会话的正文与当前激活插画打包为纸质书页式自包含 HTML 图文纪念集。
    pub fn export_illustrated_html(&self, session_id: &str) -> Result<String, String> {
        let cfg = self.get_config();
        gallery::export_illustrated_html(&self.sessions, &self.images, &cfg, session_id)
    }

    /// Milestone C：解析拖入的 ComfyUI PNG（读取 tEXt/iTXt）或 API JSON，并产出节点绑定 Diff 提案。
    pub async fn analyze_comfy_workflow(
        &self,
        workflow_json: Option<String>,
        png_base64: Option<String>,
        connector: Option<Connector>,
    ) -> Result<(String, ComfyBindingProposal), String> {
        let raw_json = if let Some(json_str) = workflow_json.filter(|s| !s.trim().is_empty()) {
            json_str
        } else if let Some(b64) = png_base64.filter(|s| !s.trim().is_empty()) {
            let clean = b64.split_once(',').map(|(_, r)| r).unwrap_or(&b64);
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(clean.trim())
                .map_err(|e| format!("PNG base64 解码失败: {e}"))?;
            zip_extract::extract_comfy_prompt_from_png(&bytes)
                .ok_or_else(|| "未在该 PNG 元数据中找到 ComfyUI prompt 工作流块".to_string())?
        } else {
            return Err("请提供 ComfyUI API JSON 或包含工作流元数据的 PNG 图片".to_string());
        };

        let (_tx, rx) = watch::channel(false);
        let proposal =
            prompt_director::bind_comfy_workflow(connector.as_ref(), &raw_json, rx).await?;
        Ok((raw_json, proposal))
    }

    /// Milestone B：从角色卡描述与世界书提炼角色外貌 DNA。
    pub async fn extract_dna(
        &self,
        connector: &Connector,
        character_id: &str,
        character_name: &str,
        card_description: &str,
        worldbook_excerpt: &str,
    ) -> Result<CharacterDnaEntry, String> {
        let (_tx, rx) = watch::channel(false);
        prompt_director::extract_character_dna(
            connector,
            character_id,
            character_name,
            card_description,
            worldbook_excerpt,
            rx,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    fn build_generate_request(
        &self,
        cfg: &ImageGenConfig,
        profile: &ImageGenProfile,
        prompt: String,
        negative_prompt: String,
        width: u32,
        height: u32,
        aspect: String,
        seed: u64,
        init_image: Option<Vec<u8>>,
        mask_image: Option<Vec<u8>>,
        denoising_strength: Option<f32>,
        ignore_references: bool,
    ) -> Result<GenerateRequest, String> {
        let active_vibes = if profile.provider == ImageProviderKind::Novelai {
            active_vibe_items(cfg)
        } else {
            Vec::new()
        };

        let mut active_references: Vec<(NaiReferenceItem, Vec<u8>)> = Vec::new();
        let want_refs = !ignore_references
            && (profile.provider == ImageProviderKind::Novelai
                || (profile.provider == ImageProviderKind::OpenaiCompat
                    && profile.openai_use_edits_with_refs));
        if want_refs {
            for item in cfg.nai_references.iter().filter(|r| r.enabled && !r.image_id.is_empty()) {
                if let Some(path) = self.images.file_path(&item.image_id) {
                    if let Ok(bytes) = std::fs::read(&path) {
                        active_references.push((item.clone(), bytes));
                    }
                }
            }
        }

        let comfy_workflow = if profile.provider == ImageProviderKind::Comfyui {
            cfg.comfy_workflows
                .iter()
                .find(|w| w.id == profile.comfy_workflow_id)
                .or_else(|| cfg.comfy_workflows.first())
                .cloned()
        } else {
            None
        };

        Ok(GenerateRequest {
            prompt,
            negative_prompt,
            width,
            height,
            aspect,
            seed,
            active_vibes,
            active_references,
            comfy_workflow,
            init_image,
            mask_image,
            denoising_strength,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn append_item_to_message(
        &self,
        session_id: &str,
        message_id: i64,
        slot_id: &str,
        swipe_index: usize,
        anchor_text: Option<String>,
        position: String,
        item: GeneratedImageItem,
    ) -> Result<Vec<GeneratedImageSlot>, String> {
        let msg = self
            .sessions
            .get_message(session_id, message_id)
            .ok_or_else(|| "未找到目标消息".to_string())?;
        let mut slots = read_slots_from_extra(&msg.extra);
        if let Some(existing) = slots.iter_mut().find(|s| s.slot_id == slot_id) {
            existing.items.push(item);
            existing.active_index = existing.items.len() - 1;
        } else {
            slots.push(GeneratedImageSlot {
                slot_id: slot_id.to_string(),
                swipe_index,
                anchor_text,
                position,
                active_index: 0,
                items: vec![item],
            });
        }
        self.sessions
            .merge_message_extra(session_id, message_id, json!({ "generated_images": slots }))
            .ok_or_else(|| "保存消息插画失败".to_string())?;
        Ok(slots)
    }

    fn collect_recent_context(&self, session_id: &str, target_msg_id: i64) -> String {
        let msgs = self.sessions.get_messages(session_id);
        let cfg = self.get_config();
        let before: Vec<String> = msgs
            .into_iter()
            .filter(|m| m.id < target_msg_id)
            .rev()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|m| {
                let clean = strip_image_tags_for_context(&m.content, &cfg.tag_rules);
                let clip: String = clean.chars().take(260).collect();
                format!("[{}]: {}", m.role, clip)
            })
            .collect();
        before.join("\n")
    }
}

fn active_vibe_items(cfg: &ImageGenConfig) -> Vec<NaiVibeItem> {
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

fn summarize_dna_for_director(dna: &[CharacterDnaEntry], char_id: Option<&str>) -> String {
    let mut lines = Vec::new();
    for d in dna {
        if !d.character_id.is_empty() {
            if let Some(cid) = char_id {
                if d.character_id != cid {
                    continue;
                }
            }
        }
        let outfit_names: Vec<&str> = d.outfits.iter().map(|o| o.name.as_str()).collect();
        lines.push(format!(
            "- @{} (outfits: {}): {}",
            d.name,
            if outfit_names.is_empty() {
                "default".to_string()
            } else {
                outfit_names.join("/")
            },
            d.permanent_tags.chars().take(120).collect::<String>()
        ));
    }
    lines.join("\n")
}

fn current_swipe_index(extra: &Value) -> usize {
    extra
        .get("swipe_id")
        .or_else(|| extra.get("swipe_index"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0) as usize
}

pub fn read_slots_from_extra(extra: &Value) -> Vec<GeneratedImageSlot> {
    extra
        .get("generated_images")
        .and_then(|v| serde_json::from_value::<Vec<GeneratedImageSlot>>(v.clone()).ok())
        .unwrap_or_default()
}
