//! 生成前只询问一次。保留本次已经解析的画面和参考图，确认时不重新调用提词模型。
//! 不落盘，不把提示词发回前端，也不让旧客户端的布尔参数代替确认。

use super::{
    config::{ImageGenConfig, ImageGenProfile, ImageProviderKind},
    nai_advanced::{estimate_anlas, AnlasEstimate},
    providers::{novelai::request_dimensions, GenerateRequest},
    route_policy::RouteDecision,
    DirectGenerateResult, GenerateResult, ImageGenService,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

const LIFETIME: Duration = Duration::from_secs(120);
const MAX_PENDING: usize = 8;
const MAX_PENDING_BYTES: usize = 128 * 1024 * 1024;
const STALE: &str = "本次生图确认已过期、已处理或配置已变更。请重新发起生成。";

#[derive(Debug)]
pub enum GenerationError {
    Failed(String),
    Confirmation { id: String, estimate: AnlasEstimate },
    ImageConfirmation { id: String, reason: String },
}

impl From<String> for GenerationError {
    fn from(reason: String) -> Self {
        Self::Failed(reason)
    }
}

pub(super) struct MessageTarget {
    pub session_id: String,
    pub message_id: i64,
    pub created_at: String,
    pub content_digest: [u8; 32],
    pub slot_id: String,
    pub swipe_index: usize,
    pub anchor_text: Option<String>,
    pub position: String,
}

pub(super) struct PreparedImage {
    pub config: Weak<ImageGenConfig>,
    pub job: super::ImageJob,
    pub request: GenerateRequest,
    pub decision: RouteDecision,
    pub raw_scene: String,
    pub caption: Option<String>,
    pub target: Option<MessageTarget>,
}

impl PreparedImage {
    fn bytes(&self) -> usize {
        let req = &self.request;
        req.prompt.len()
            + req.negative_prompt.len()
            + req
                .active_references
                .iter()
                .map(|(_, bytes)| bytes.len())
                .sum::<usize>()
            + req
                .active_vibes
                .iter()
                .map(|item| item.encoding.len())
                .sum::<usize>()
            + self.raw_scene.len()
            + self.caption.as_ref().map_or(0, String::len)
            + self
                .target
                .as_ref()
                .and_then(|t| t.anchor_text.as_ref())
                .map_or(0, String::len)
    }
}

type PendingImages = HashMap<String, (Instant, PreparedImage)>;

#[derive(Default)]
pub(super) struct SpendConfirmations {
    pending: Arc<Mutex<PendingImages>>,
}

impl SpendConfirmations {
    pub fn clear(&self) {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub fn cancel_job(&self, job: &str) -> bool {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let before = pending.len();
        pending.retain(|_, (_, image)| image.job.id() != job);
        before != pending.len()
    }

    fn keep(&self, image: PreparedImage) -> Result<String, String> {
        let id = uuid::Uuid::new_v4().to_string();
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        image.job.check()?;
        pending.retain(|_, (created, _)| created.elapsed() < LIFETIME);
        let bytes = pending.values().map(|(_, p)| p.bytes()).sum::<usize>();
        if pending.len() >= MAX_PENDING || bytes + image.bytes() > MAX_PENDING_BYTES {
            return Err(
                "等待确认的图片过多或参考图过大，请处理已有确认或减少参考图后重试。".into(),
            );
        }
        pending.insert(id.clone(), (Instant::now(), image));
        // 即使界面被直接关闭也会回收临时图片。定时器不延长服务的生命周期。
        let weak = Arc::downgrade(&self.pending);
        let key = id.clone();
        tokio::spawn(async move {
            tokio::time::sleep(LIFETIME).await;
            if let Some(items) = weak.upgrade() {
                items.lock().unwrap_or_else(|e| e.into_inner()).remove(&key);
            }
        });
        Ok(id)
    }

    fn take(
        &self,
        id: &str,
        message: bool,
        approved: bool,
    ) -> Result<Option<PreparedImage>, String> {
        let selected = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        let (created, image) = selected.ok_or_else(|| STALE.to_string())?;
        if created.elapsed() >= LIFETIME || message != image.target.is_some() {
            return Err(STALE.into());
        }
        Ok(approved.then_some(image))
    }
}

pub(crate) fn image_notice(profile: &ImageGenProfile, width: u32, height: u32) -> String {
    let name: String = profile
        .name
        .chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect();
    let engine = match profile.provider {
        ImageProviderKind::Novelai => "NovelAI",
        ImageProviderKind::OpenaiCompat => "OpenAI 兼容",
        ImageProviderKind::GeminiNative => "Gemini",
        ImageProviderKind::SdWebui => "SD WebUI",
        ImageProviderKind::Comfyui => "ComfyUI",
    };
    let count = if profile.provider == ImageProviderKind::Comfyui {
        "1 次工作流提交，出图数量由工作流决定"
    } else {
        "计划出图 1 张"
    };
    format!("{name}（{engine}）· {count} · 目标 {width} × {height}")
}

impl ImageGenService {
    pub(super) fn check_spend(
        &self,
        cfg: &ImageGenConfig,
        profile: &ImageGenProfile,
        image: PreparedImage,
        interactive: bool,
    ) -> Result<PreparedImage, GenerationError> {
        if !interactive {
            return Err(GenerationError::Failed(
                "本次生成可能产生费用。请前往生图工作台，使用「引擎与试画」手动确认。".into(),
            ));
        }
        let req = &image.request;
        let (width, height) = if profile.provider == ImageProviderKind::Novelai {
            request_dimensions(req.width, req.height)
        } else {
            (req.width, req.height)
        };
        let mut reason = image_notice(profile, width, height);
        if profile.provider == ImageProviderKind::OpenaiCompat
            && profile.openai_fallback_chat
            && (!profile.openai_use_edits_with_refs || req.active_references.is_empty())
        {
            reason.push_str(
                "。图片接口返回 404 或 405 时，将回退到同一服务的聊天接口再尝试一次，最多提交两次",
            );
        }
        if profile.provider == ImageProviderKind::SdWebui && profile.sd_enable_hr {
            reason.push_str(&format!(
                "。已开启高清修复，放大倍率 {:.2}",
                profile.sd_hr_scale.clamp(1.1, 2.5)
            ));
        }
        if profile.provider != ImageProviderKind::Novelai || !cfg.display.confirm_anlas_spend {
            let id = self.confirmations.keep(image)?;
            return Err(GenerationError::ImageConfirmation { id, reason });
        }
        // 按实际选择的引擎和最终请求估算，不把未使用的参考图计入费用。
        let mut estimate = estimate_anlas(
            profile,
            width,
            height,
            req.active_vibes.len(),
            req.active_references.len(),
            true,
        );
        estimate.reasons.insert(0, reason);
        let id = self.confirmations.keep(image)?;
        Err(GenerationError::Confirmation { id, estimate })
    }

    pub(super) fn config_for_image(
        &self,
        image: &PreparedImage,
    ) -> Result<Arc<ImageGenConfig>, String> {
        let cfg = self.config_snapshot();
        if !image.config.ptr_eq(&Arc::downgrade(&cfg)) {
            return Err(STALE.into());
        }
        Ok(cfg)
    }

    pub async fn decide_direct(
        &self,
        id: &str,
        approved: bool,
    ) -> Result<Option<DirectGenerateResult>, String> {
        match self.confirmations.take(id, false, approved)? {
            Some(image) => self.render_direct(image).await.map(Some),
            None => Ok(None),
        }
    }

    pub async fn decide_message(
        &self,
        id: &str,
        approved: bool,
    ) -> Result<Option<GenerateResult>, String> {
        match self.confirmations.take(id, true, approved)? {
            Some(image) => self.render_message(image).await.map(Some),
            None => Ok(None),
        }
    }
}
