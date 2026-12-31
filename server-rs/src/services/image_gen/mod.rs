// Kedai 全栈生图核心服务（Milestone A + B + C 统一架构）。
//
// 职责：
//   - 管理 DATA_DIR/image_gen.json 配置（API Key 经 secret_store 加密）
//   - 并发限流 + 运行中任务取消通道
//   - 编排副 API 析图 / 标签解析 / SFW-NSFW 路由 / 画风与 @角色 DNA 拼装 / 五大引擎出图 / 落盘挂载消息 extra
//   - 全会话画廊检索 + 纸质书页式图文 HTML 导出
//   - 角色外貌 DNA 一键提炼 + AI 自然语言改图重写 + ComfyUI PNG/JSON 节点智能绑定 + Inpaint
pub use mori_image_gen::{
    config, nai_advanced, prompt_director, providers, route_policy, tags, zip_extract,
};
mod attachment;
pub(crate) use attachment::validate_branch;
pub mod gallery;
mod inpaint;
mod jobs;
pub(crate) use jobs::ImageJob;
mod spend;
pub(crate) use spend::image_notice;
pub use spend::GenerationError;
use spend::{MessageTarget, PreparedImage, SpendConfirmations};

#[cfg(test)]
mod tests;

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;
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
use prompt_director::{ComfyBindingProposal, DirectedScene};
use providers::{dimensions_for_profile, dispatch_generate, random_seed, GenerateRequest};
use route_policy::decide_profile;
use tags::{
    compose_final_prompt, extract_inline_tags, strip_image_tags_for_context,
    summarize_dna_for_director,
};

pub struct ImageGenService {
    data_dir: PathBuf,
    config: Mutex<Arc<ImageGenConfig>>,
    confirmations: SpendConfirmations,
    images: Arc<ImageService>,
    sessions: Arc<SessionService>,
    semaphore: Mutex<Arc<Semaphore>>,
    jobs: jobs::JobRegistry,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenerateMessageInput {
    pub session_id: String,
    pub message_id: i64,
    #[serde(default)]
    pub slot_id: Option<String>,
    #[serde(default)]
    pub swipe_index: Option<usize>,
    #[serde(default)]
    pub anchor_text: Option<String>,
    #[serde(default)]
    pub prompt_override: Option<String>,
    #[serde(default)]
    pub negative_override: Option<String>,
    #[serde(default)]
    pub caption_override: Option<String>,
    #[serde(default)]
    pub aspect_override: Option<String>,
    #[serde(default)]
    pub profile_id_override: Option<String>,
    #[serde(default)]
    pub style_id_override: Option<String>,
    #[serde(default)]
    pub seed_override: Option<u64>,
    #[serde(default)]
    pub position: Option<String>,
    // 兼容旧调用方的字段，不能通过请求体跳过本次确认。
    #[serde(skip_deserializing)]
    pub confirmed_spend: bool,
    #[serde(default)]
    pub job_id: Option<String>,
    /// 由路由层注入的当前角色卡与绑定世界书外观摘录（内部字段，不从外部反序列化）
    #[serde(default, skip_deserializing)]
    pub character_context: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DirectGenerateInput {
    pub prompt: String,
    #[serde(default)]
    pub negative_prompt: String,
    #[serde(default)]
    pub aspect: String,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub style_id: Option<String>,
    #[serde(default)]
    pub seed: Option<u64>,
    #[serde(default)]
    pub caption: Option<String>,
    // 兼容旧调用方的字段，不能通过请求体跳过本次确认。
    #[serde(skip_deserializing)]
    pub confirmed_spend: bool,
    #[serde(default)]
    pub job_id: Option<String>,
    /// 试画时可选临时忽略已启用的全局参考图（便于单独验证纯文生图）
    #[serde(default)]
    pub ignore_references: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InpaintInput {
    #[serde(default)]
    pub job_id: Option<String>,
    pub session_id: String,
    pub message_id: i64,
    pub slot_id: String,
    pub source_image_id: String,
    pub mask_base64: String,
    pub prompt: String,
    #[serde(default)]
    pub negative_prompt: String,
    #[serde(default)]
    pub denoising_strength: Option<f32>,
    #[serde(default)]
    pub profile_id: Option<String>,
    #[serde(default)]
    pub seed: Option<u64>,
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

pub(super) fn message_digest(msg: &crate::models::types::MessageRecord) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(msg.created_at.as_bytes());
    hash.update([0]);
    hash.update(msg.content.as_bytes());
    hash.update([0]);
    hash.update(current_swipe_index(&msg.extra).to_be_bytes());
    hash.finalize().into()
}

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
            config: Mutex::new(Arc::new(cfg)),
            confirmations: SpendConfirmations::default(),
            images,
            sessions,
            semaphore: Mutex::new(Arc::new(Semaphore::new(permits))),
            jobs: jobs::JobRegistry::default(),
        }
    }

    pub fn get_config(&self) -> ImageGenConfig {
        self.config_snapshot().as_ref().clone()
    }

    pub(crate) fn config_snapshot(&self) -> Arc<ImageGenConfig> {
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
        *guard = Arc::new(merged.clone());
        self.confirmations.clear();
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
        self.jobs.cancel(job_id) | self.confirmations.cancel_job(job_id)
    }

    fn current_semaphore(&self) -> Arc<Semaphore> {
        self.semaphore
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 探测指定 Profile 的后端连通性与元数据。
    pub async fn probe_profile(&self, profile_id: &str) -> Result<Value, String> {
        let cfg = self.get_config();
        let (profile, _) = decide_profile(&cfg, Some(profile_id), None, "")?;
        providers::probe_provider(&profile).await
    }

    /// 工具调用没有用户确认界面，不能代替用户同意消费。
    pub async fn generate_direct(
        &self,
        input: DirectGenerateInput,
    ) -> Result<DirectGenerateResult, String> {
        match self.generate_direct_inner(input, false).await {
            Ok(result) => Ok(result),
            Err(GenerationError::Failed(reason)) => Err(reason),
            Err(
                GenerationError::Confirmation { .. } | GenerationError::ImageConfirmation { .. },
            ) => Err("请前往生图工作台手动确认。".into()),
        }
    }

    pub async fn generate_direct_for_ui(
        &self,
        input: DirectGenerateInput,
    ) -> Result<DirectGenerateResult, GenerationError> {
        self.generate_direct_inner(input, true).await
    }

    async fn generate_direct_inner(
        &self,
        input: DirectGenerateInput,
        interactive: bool,
    ) -> Result<DirectGenerateResult, GenerationError> {
        let cfg = self.config_snapshot();
        let prompt_trimmed = input.prompt.trim();
        if prompt_trimmed.is_empty() {
            return Err("生图提示词不能为空".to_string().into());
        }

        let (profile, decision) =
            decide_profile(&cfg, input.profile_id.as_deref(), None, prompt_trimmed)?;

        let style = input
            .style_id
            .as_deref()
            .and_then(|sid| cfg.style_presets.iter().find(|s| s.id == sid))
            .or_else(|| cfg.active_style());

        let (final_prompt, final_neg) = compose_final_prompt(
            prompt_trimmed,
            &input.negative_prompt,
            style,
            &cfg.character_dna,
            None,
        );

        let aspect = if !input.aspect.trim().is_empty() {
            input.aspect.trim().to_string()
        } else if let Some(st) = style.filter(|s| !s.aspect_override.trim().is_empty()) {
            st.aspect_override.clone()
        } else {
            cfg.display.default_aspect.clone()
        };
        let (width, height) = dimensions_for_profile(&aspect, &profile);

        let request = self.build_generate_request(
            &cfg,
            &profile,
            final_prompt,
            final_neg,
            width,
            height,
            aspect,
            input.seed.unwrap_or_else(random_seed),
            None,
            None,
            None,
            input.ignore_references,
        )?;
        let image = PreparedImage {
            config: Arc::downgrade(&cfg),
            job: self.start_job(input.job_id.as_deref(), None)?,
            request,
            decision,
            raw_scene: prompt_trimmed.to_string(),
            caption: input.caption.filter(|s| !s.trim().is_empty()),
            target: None,
        };
        let ready = self.check_spend(&cfg, &profile, image, interactive)?;
        Ok(self.render_direct(ready).await?)
    }

    /// 为指定会话消息生成插画（支持副 API 析图、社区标签提取、划词生图、改词重绘、Swipe 分支绑定）。
    pub async fn generate_for_message(
        &self,
        input: GenerateMessageInput,
        director_connector: Option<Connector>,
    ) -> Result<GenerateResult, GenerationError> {
        let job = self.start_job(input.job_id.as_deref(), None)?;
        self.generate_for_message_at(self.config_snapshot(), input, director_connector, job)
            .await
    }

    pub(crate) async fn generate_for_message_at(
        &self,
        cfg: Arc<ImageGenConfig>,
        input: GenerateMessageInput,
        director_connector: Option<Connector>,
        job: ImageJob,
    ) -> Result<GenerateResult, GenerationError> {
        if !Arc::ptr_eq(&cfg, &self.config_snapshot()) {
            return Err("生图配置已变更，请重新发起生成。".to_string().into());
        }
        let msg = self
            .sessions
            .get_message(&input.session_id, input.message_id)
            .ok_or_else(|| "未找到目标消息".to_string())?;
        let session = self.sessions.get(&input.session_id);
        let char_id = session.as_ref().map(|s| s.character_id.as_str());

        job.check_message(&msg)?;
        validate_branch(&msg, input.swipe_index, input.slot_id.as_deref())?;
        let res = self
            .generate_for_message_inner(&cfg, &input, &msg, char_id, director_connector, job)
            .await;
        Ok(self.render_message(res?).await?)
    }

    #[allow(clippy::too_many_arguments)]
    async fn generate_for_message_inner(
        &self,
        cfg: &Arc<ImageGenConfig>,
        input: &GenerateMessageInput,
        msg: &crate::models::types::MessageRecord,
        char_id: Option<&str>,
        director_connector: Option<Connector>,
        job: ImageJob,
    ) -> Result<PreparedImage, GenerationError> {
        let target_text = input
            .anchor_text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(msg.content.as_str());

        // 1. 决定提示词来源：手动覆盖 > 内联标签 > 副 API 析图 > 原文摘录
        let base_profile = match input.profile_id_override.as_deref().map(str::trim) {
            Some(id) if !id.is_empty() => Some(
                cfg.profiles
                    .iter()
                    .find(|p| p.id == id)
                    .ok_or_else(|| "所选生图引擎已不存在，请重新选择。".to_string())?,
            ),
            _ => cfg.active_profile(),
        };
        let base_profile_kind = base_profile.map(|p| p.provider.clone()).unwrap_or_default();
        let base_model_name = base_profile.map(|p| p.model.as_str()).unwrap_or("");

        let (raw_prompt, raw_neg, directed_aspect, directed_caption, directed_rating) =
            if let Some(p_ov) = input
                .prompt_override
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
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
                    let resolved =
                        first_tag.resolve_prompt(&base_profile_kind, &cfg.director.target_dialect);
                    (
                        resolved,
                        first_tag.negative.clone(),
                        input.aspect_override.clone().unwrap_or_default(),
                        input
                            .caption_override
                            .clone()
                            .or_else(|| Some(first_tag.description.chars().take(18).collect())),
                        None,
                    )
                } else if cfg.director.enabled {
                    if let Some(conn) = director_connector {
                        let recent =
                            self.collect_recent_context(&input.session_id, input.message_id);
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
                            job.receiver(),
                        )
                        .await?;
                        (
                            directed.prompt,
                            directed.negative_prompt,
                            if input
                                .aspect_override
                                .as_deref()
                                .is_some_and(|s| !s.trim().is_empty())
                            {
                                input.aspect_override.clone().unwrap_or_default()
                            } else {
                                directed.aspect
                            },
                            input.caption_override.clone().or_else(|| {
                                (!directed.caption.is_empty()).then_some(directed.caption)
                            }),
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
        let (final_prompt, final_neg) =
            compose_final_prompt(&raw_prompt, &raw_neg, style, &cfg.character_dna, char_id);

        let aspect = if !directed_aspect.trim().is_empty() {
            directed_aspect.trim().to_string()
        } else if let Some(st) = style.filter(|s| !s.aspect_override.trim().is_empty()) {
            st.aspect_override.clone()
        } else {
            cfg.display.default_aspect.clone()
        };
        let (width, height) = dimensions_for_profile(&aspect, &profile);

        let request = self.build_generate_request(
            cfg,
            &profile,
            final_prompt,
            final_neg,
            width,
            height,
            aspect,
            input.seed_override.unwrap_or_else(random_seed),
            None,
            None,
            None,
            false,
        )?;

        // 在弹出费用确认前固定会话、消息、分支和插画位置。
        let swipe_index = input
            .swipe_index
            .unwrap_or_else(|| current_swipe_index(&msg.extra));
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

        job.check()?;
        let image = PreparedImage {
            config: Arc::downgrade(cfg),
            job,
            request,
            decision,
            raw_scene: target_text.chars().take(240).collect(),
            caption: directed_caption,
            target: Some(MessageTarget {
                session_id: input.session_id.clone(),
                message_id: input.message_id,
                created_at: msg.created_at.clone(),
                content_digest: message_digest(msg),
                slot_id,
                swipe_index,
                anchor_text: input.anchor_text.clone(),
                position,
            }),
        };
        self.check_spend(cfg, &profile, image, true)
    }

    /// 确认前后的输入完全一致，统一使用已组装好的请求。
    async fn render_prepared(
        &self,
        image: &PreparedImage,
    ) -> Result<(GeneratedImageItem, ImageRef), String> {
        let _permit = image.job.acquire(self.current_semaphore()).await?;
        let cfg = self.config_for_image(image)?;
        let profile = cfg
            .profiles
            .iter()
            .find(|p| p.id == image.decision.profile_id)
            .ok_or_else(|| "所选生图引擎已不存在，请重新选择。".to_string())?;
        if let Some(target) = &image.target {
            let matches = self
                .sessions
                .get_message(&target.session_id, target.message_id)
                .is_some_and(|msg| {
                    msg.created_at == target.created_at
                        && message_digest(&msg) == target.content_digest
                        && validate_branch(&msg, Some(target.swipe_index), Some(&target.slot_id))
                            .is_ok()
                });
            if !matches {
                return Err("原消息已不存在，已停止生图。".into());
            }
        }

        let started = Instant::now();
        let req = &image.request;
        image.job.check()?;
        let out = dispatch_generate(profile, req, &cfg.display, image.job.receiver()).await?;
        let saved = if image.target.is_some() {
            self.images.save("illust", &out.mime, &out.bytes)
        } else {
            self.images.save_generated(&out.mime, &out.bytes)
        }
        .map_err(|_| "图片已生成，但本地保存失败。请核对服务商记录和费用。")?;
        let item = GeneratedImageItem {
            id: saved.id.clone(),
            mime: out.mime,
            width: out.width,
            height: out.height,
            aspect: req.aspect.clone(),
            prompt: req.prompt.clone(),
            negative_prompt: req.negative_prompt.clone(),
            raw_scene: Some(image.raw_scene.clone()),
            caption: image.caption.clone(),
            provider: out.provider_label,
            model: out.model_used,
            seed: out.seed,
            rating: Some(image.decision.rating.clone()),
            elapsed_ms: started.elapsed().as_millis() as u64,
            created_at: now_iso(),
        };
        Ok((item, saved))
    }

    async fn render_direct(&self, image: PreparedImage) -> Result<DirectGenerateResult, String> {
        let (item, image_ref) = self.render_prepared(&image).await?;
        Ok(DirectGenerateResult {
            job_id: image.job.id.clone(),
            item,
            image_ref,
        })
    }

    async fn render_message(&self, image: PreparedImage) -> Result<GenerateResult, String> {
        let target = image
            .target
            .as_ref()
            .ok_or_else(|| "缺少生图目标消息".to_string())?;
        let (item, _) = self.render_prepared(&image).await?;
        let slots = self.append_item_to_message(target, &item)?;
        Ok(GenerateResult {
            job_id: image.job.id.clone(),
            slot_id: target.slot_id.clone(),
            item,
            slots,
            routed_by_policy: image.decision.routed_by_policy,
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
        self.edit_image_slots(session_id, message_id, |_, slots| {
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

            Ok(())
        })
    }

    pub(crate) fn local_history(
        &self,
        offset: usize,
        limit: usize,
    ) -> Result<(Vec<GalleryEntry>, usize), String> {
        gallery::local_history(&self.sessions, &self.images, offset, limit)
    }

    /// Milestone B：全会话艺术画廊聚合检索（支持按 session_id / character_id / rating 筛选）。
    pub fn list_gallery(
        &self,
        session_id: Option<&str>,
        character_id: Option<&str>,
        rating: Option<&str>,
        limit: usize,
    ) -> Vec<GalleryEntry> {
        gallery::list_gallery(
            &self.sessions,
            &self.images,
            session_id,
            character_id,
            rating,
            limit,
        )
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

    /// Milestone B：从角色卡描述、世界书与可选角色立绘（图文双读）提炼角色外貌 DNA。
    pub async fn extract_dna(
        &self,
        connector: &Connector,
        character_id: &str,
        character_name: &str,
        card_description: &str,
        worldbook_excerpt: &str,
        avatar_ref: Option<crate::models::types::ImageRef>,
    ) -> Result<CharacterDnaEntry, String> {
        let (_tx, rx) = watch::channel(false);
        prompt_director::extract_character_dna(
            connector,
            character_id,
            character_name,
            card_description,
            worldbook_excerpt,
            avatar_ref,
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
                    && profile.openai_use_edits_with_refs)
                || (profile.provider == ImageProviderKind::GeminiNative
                    && profile.gemini_use_refs));
        if want_refs {
            for item in cfg
                .nai_references
                .iter()
                .filter(|r| r.enabled && !r.image_id.is_empty())
            {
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

    pub(crate) fn collect_recent_context(&self, session_id: &str, target_msg_id: i64) -> String {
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

pub use gallery::read_slots_from_extra;
use gallery::{active_vibe_items, current_swipe_index};
