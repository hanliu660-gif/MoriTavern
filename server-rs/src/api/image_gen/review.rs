//! Auxiliary model requests and inpainting are separately approved before any connector runs.
//! Pending data stays in this AppState only. A decision contains no editable request fields.

use super::{
    conflict_json, ok_json, validation, AbsorbStyleBody, AnalyzeComfyBody, AppState,
    ExtractDnaBody, GenerateMessageInput, ImageGenConfig, ImageProviderKind, ImageSubmission,
    InpaintInput, Response, RewriteBody,
};
use crate::services::image_gen::{image_notice, tags::extract_inline_tags, ImageJob};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

const EXPIRY: Duration = Duration::from_secs(120);
const EXPIRED: &str = "确认已失效，或目标、配置发生了变化。请重新发起操作。";
const NO_MESSAGE: &str = "原消息不存在，请先重新打开会话。";
const MAX_BYTES: usize = 64 * 1024 * 1024;

struct Ticket {
    created: Instant,
    cfg: Weak<ImageGenConfig>,
    stamp: [u8; 32],
    body: Box<dyn Any + Send>,
    bytes: usize,
    job: Option<ImageJob>,
}

#[derive(Default)]
pub(crate) struct Pending(Arc<Mutex<HashMap<String, Ticket>>>);

impl Pending {
    pub(super) fn cancel(&self, job: &str) -> bool {
        let mut items = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let len = items.len();
        items.retain(|_, v| v.job.as_ref().is_none_or(|j| j.id() != job));
        len != items.len()
    }

    pub(super) fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    fn keep(&self, ticket: Ticket) -> Result<String, String> {
        let mut items = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(job) = ticket.job.as_ref() {
            job.check()?;
        }
        items.retain(|_, v| v.created.elapsed() < EXPIRY);
        let used = items.values().map(|v| v.bytes).sum::<usize>();
        if items.len() >= 8 || ticket.bytes.saturating_add(used) > MAX_BYTES {
            return Err("等待确认的内容过多，请先处理已有请求或减小图片。".into());
        }
        let id = format!("review-{}", uuid::Uuid::new_v4());
        items.insert(id.clone(), ticket);
        let pending = Arc::downgrade(&self.0);
        let key = id.clone();
        tokio::spawn(async move {
            tokio::time::sleep(EXPIRY).await;
            if let Some(items) = pending.upgrade() {
                items.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
            }
        });
        Ok(id)
    }
}

pub(super) struct Question {
    reason: String,
    image: bool,
    stamp: [u8; 32],
}

fn snapshot(value: impl Serialize) -> Result<[u8; 32], String> {
    let mut hash = Sha256::new();
    serde_json::to_writer(&mut hash, &value).map_err(|_| "无法核对确认所需的资料。")?;
    Ok(hash.finalize().into())
}

fn model(
    state: &AppState,
    cfg: &ImageGenConfig,
    purpose: &str,
    subject: impl Serialize,
) -> Result<Option<Question>, String> {
    let (id, model) = crate::services::aux_api_service::checked_aux_target(
        &state.config.data_dir,
        &cfg.director.connection_id,
        &cfg.director.model_override,
    )?;
    let stamp = {
        let settings = state.settings.lock().unwrap_or_else(|e| e.into_inner());
        if !id.is_empty() && !settings.connections.iter().any(|c| c.id == id && c.enabled) {
            return Err("所选辅助连接已停用或被删除，请重新选择。".into());
        }
        snapshot((
            &id,
            &model,
            &settings.active_connection_id,
            &settings.connections,
            subject,
        ))?
    };
    Ok(Some(Question {
        reason: purpose.to_string(),
        image: false,
        stamp,
    }))
}

fn message(
    state: &AppState,
    session_id: &str,
    message_id: i64,
) -> Result<crate::models::types::MessageRecord, String> {
    state
        .sessions
        .get_message(session_id, message_id)
        .ok_or_else(|| NO_MESSAGE.to_owned())
}

pub(super) trait Review: Serialize + Send + 'static {
    fn job_target(&self) -> Option<(Option<&str>, &str, i64)> {
        None
    }
    fn question(
        &mut self,
        state: &AppState,
        cfg: &ImageGenConfig,
    ) -> Result<Option<Question>, String>;
    // 等候用户确认时只保存输入和摘要，复核时再取得实际提交的资料。
    fn discard_snapshot(&mut self) {}
}

impl Review for GenerateMessageInput {
    fn job_target(&self) -> Option<(Option<&str>, &str, i64)> {
        Some((self.job_id.as_deref(), &self.session_id, self.message_id))
    }
    fn question(
        &mut self,
        state: &AppState,
        cfg: &ImageGenConfig,
    ) -> Result<Option<Question>, String> {
        if !cfg.director.enabled
            || self
                .prompt_override
                .as_ref()
                .is_some_and(|s| !s.trim().is_empty())
        {
            return Ok(None);
        }
        let msg = message(state, &self.session_id, self.message_id)?;
        crate::services::image_gen::validate_branch(
            &msg,
            self.swipe_index,
            self.slot_id.as_deref(),
        )?;
        let text = self
            .anchor_text
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&msg.content);
        if !extract_inline_tags(text, &cfg.tag_rules).is_empty() {
            return Ok(None);
        }
        let session = state.sessions.get(&self.session_id).ok_or(NO_MESSAGE)?;
        self.character_context = super::build_character_context(state, &self.session_id, text);
        let recent = state
            .image_gen
            .collect_recent_context(&self.session_id, self.message_id);
        model(
            state,
            cfg,
            "将画面描述、近期剧情和相关角色设定交给辅助模型整理成生图提示词。出图前会另行确认。",
            (&msg, session.character_id, &self.character_context, recent),
        )
    }
    fn discard_snapshot(&mut self) {
        self.character_context = None;
    }
}

impl Review for RewriteBody {
    fn job_target(&self) -> Option<(Option<&str>, &str, i64)> {
        Some((self.job_id.as_deref(), &self.session_id, self.message_id))
    }
    fn question(
        &mut self,
        state: &AppState,
        cfg: &ImageGenConfig,
    ) -> Result<Option<Question>, String> {
        if self.instruction.trim().is_empty() {
            return Err("请描述你希望修改的画面细节。".into());
        }
        if let Some(id) = self
            .profile_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !cfg.profiles.iter().any(|p| p.id == id) {
                return Err("所选生图引擎已不存在，请重新选择。".into());
            }
        }
        let msg = message(state, &self.session_id, self.message_id)?;
        crate::services::image_gen::validate_branch(&msg, None, Some(&self.slot_id))?;
        model(
            state,
            cfg,
            "将原提示词、负面提示词和修改要求交给辅助模型改写。出图前会另行确认。",
            &msg,
        )
    }
}

impl Review for ExtractDnaBody {
    fn question(
        &mut self,
        state: &AppState,
        cfg: &ImageGenConfig,
    ) -> Result<Option<Question>, String> {
        use super::{
            extract_card_extra_field, load_character_avatar_ref, select_relevant_worldbook_excerpt,
            DnaSource,
        };
        let Some(ch) = state.characters.get(&self.character_id) else {
            return Err("未找到指定角色卡。".into());
        };
        let display_name = if ch.chara_name.trim().is_empty() {
            ch.name.trim()
        } else {
            ch.chara_name.trim()
        };
        let wb_entries = state
            .world_books
            .collect_entries_for_character(&self.character_id);
        let wb_excerpt = select_relevant_worldbook_excerpt(&wb_entries, display_name, 3000);

        let mut card_desc: String = ch.description.trim().chars().take(3500).collect();
        let personality = extract_card_extra_field(ch.data_raw.as_ref(), "personality", 600);
        if !personality.is_empty() && !card_desc.contains(&personality) {
            if !card_desc.is_empty() {
                card_desc.push_str("\n\n");
            }
            card_desc.push_str(&personality);
        }

        let avatar_ref = load_character_avatar_ref(
            &state.config.data_dir,
            ch.avatar_path.as_deref(),
            display_name,
        );

        let has_avatar = avatar_ref.is_some();
        self.source = Some(DnaSource {
            display_name: display_name.to_owned(),
            card_desc,
            wb_excerpt,
            avatar_ref,
        });
        let purpose = if has_avatar {
            "将角色描述、相关世界书条目和头像交给辅助模型提取外貌描述。"
        } else {
            "将角色描述和相关世界书条目交给辅助模型提取外貌描述。本次不发送头像。"
        };
        model(state, cfg, purpose, (&ch, &wb_entries, &self.source))
    }
    fn discard_snapshot(&mut self) {
        self.source = None;
    }
}

impl Review for AnalyzeComfyBody {
    fn question(
        &mut self,
        state: &AppState,
        cfg: &ImageGenConfig,
    ) -> Result<Option<Question>, String> {
        if !self.use_llm {
            return Ok(None);
        }
        model(
            state,
            cfg,
            "将工作流的节点信息交给辅助模型分析绑定位置。",
            (),
        )
    }
}

impl Review for AbsorbStyleBody {
    fn question(
        &mut self,
        state: &AppState,
        cfg: &ImageGenConfig,
    ) -> Result<Option<Question>, String> {
        if self.prompt_text.trim().is_empty()
            && self
                .image_data_url
                .as_deref()
                .unwrap_or_default()
                .trim()
                .is_empty()
        {
            return Err("请先选择图片或输入提示词。".into());
        }
        model(
            state,
            cfg,
            "将提示词、图片中的生成参数或所选图片交给辅助模型提取画风。",
            (),
        )
    }
}

impl Review for InpaintInput {
    fn job_target(&self) -> Option<(Option<&str>, &str, i64)> {
        Some((self.job_id.as_deref(), &self.session_id, self.message_id))
    }
    fn question(
        &mut self,
        state: &AppState,
        cfg: &ImageGenConfig,
    ) -> Result<Option<Question>, String> {
        let profile = match self.profile_id.as_deref().map(str::trim) {
            Some(id) if !id.is_empty() => cfg.profiles.iter().find(|p| p.id == id),
            _ => cfg.active_profile(),
        }
        .ok_or("所选重绘引擎已不存在，请重新选择。")?;
        if !matches!(
            profile.provider,
            ImageProviderKind::SdWebui | ImageProviderKind::Comfyui
        ) {
            return Err("局部重绘需要 SD WebUI 或 ComfyUI 引擎。".into());
        }
        let msg = message(state, &self.session_id, self.message_id)?;
        crate::services::image_gen::validate_branch(&msg, None, Some(&self.slot_id))?;
        let image = state
            .images
            .file_path(&self.source_image_id)
            .filter(|p| p.is_file())
            .ok_or("原图已不存在。")?;
        let meta = image.metadata().map_err(|_| "无法读取原图。")?;
        if self.mask_base64.trim().is_empty() {
            return Err("请先绘制重绘范围。".into());
        }
        Ok(Some(Question {
            reason: format!(
                "{}。将发送原图、蒙版和重绘提示词。",
                image_notice(profile, profile.width, profile.height)
            ),
            image: true,
            stamp: snapshot((&msg, meta.len(), meta.modified().ok()))?,
        }))
    }
}

pub(super) fn authorize<T: Review>(
    state: &AppState,
    request: ImageSubmission<T>,
) -> Result<(T, Arc<ImageGenConfig>), Box<Response>> {
    authorize_inner(state, request).map(|(body, cfg, _)| (body, cfg))
}

pub(super) fn authorize_job<T: Review>(
    state: &AppState,
    request: ImageSubmission<T>,
) -> Result<(T, Arc<ImageGenConfig>, ImageJob), Box<Response>> {
    let (body, cfg, job) = authorize_inner(state, request)?;
    Ok((body, cfg, job.ok_or_else(|| validation(EXPIRED))?))
}

type Reviewed<T> = (T, Arc<ImageGenConfig>, Option<ImageJob>);
fn authorize_inner<T: Review>(
    state: &AppState,
    request: ImageSubmission<T>,
) -> Result<Reviewed<T>, Box<Response>> {
    let pending = &state.guards.image_reviews;
    let cfg = state.image_gen.config_snapshot();
    match request {
        ImageSubmission::Prepare(mut body) => {
            let job = if let Some((id, session, message_id)) = body.job_target() {
                let msg = message(state, session, message_id).map_err(validation)?;
                Some(
                    state
                        .image_gen
                        .start_job(id, Some(&msg))
                        .map_err(validation)?,
                )
            } else {
                None
            };
            let Some(question) = body.question(state, &cfg).map_err(validation)? else {
                return Ok((body, cfg, job));
            };
            body.discard_snapshot();
            let bytes = serde_json::to_vec(&body)
                .map_err(|_| validation("请求格式不正确。"))?
                .len();
            let id = pending
                .keep(Ticket {
                    created: Instant::now(),
                    cfg: Arc::downgrade(&cfg),
                    stamp: question.stamp,
                    bytes,
                    body: Box::new(body),
                    job,
                })
                .map_err(validation)?;
            let (code, notice) = if question.image {
                (
                    "IMAGE_SPEND_CONFIRM_REQUIRED",
                    "引擎可能按次计费，实际费用以服务商为准。确认重绘？",
                )
            } else {
                (
                    "MODEL_SPEND_CONFIRM_REQUIRED",
                    "本次模型调用可能产生费用，实际用量由服务商计算。确认调用？",
                )
            };
            Err(Box::new(conflict_json(
                json!({"code":code,"error":format!("{}\n{}",question.reason,notice),
                "reason":question.reason,"confirmation_id":id}),
            )))
        }
        ImageSubmission::Decision {
            confirmation_id,
            confirmed_spend,
        } => {
            let ticket = pending
                .0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&confirmation_id)
                .ok_or_else(|| validation(EXPIRED))?;
            let mut body = *ticket
                .body
                .downcast::<T>()
                .map_err(|_| validation(EXPIRED))?;
            if !confirmed_spend {
                return Err(Box::new(ok_json(json!({"ok":true,"cancelled":true}))));
            }
            if ticket.created.elapsed() >= EXPIRY
                || !ticket.cfg.ptr_eq(&Arc::downgrade(&cfg))
                || body
                    .question(state, &cfg)
                    .map_err(validation)?
                    .is_none_or(|q| q.stamp != ticket.stamp)
            {
                return Err(Box::new(validation(EXPIRED)));
            }
            if let Some(job) = ticket.job.as_ref() {
                job.check().map_err(validation)?;
            }
            Ok((body, cfg, ticket.job))
        }
    }
}
