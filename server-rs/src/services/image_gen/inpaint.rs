use super::{
    current_swipe_index, dispatch_generate, now_iso, random_seed, GenerateResult,
    GeneratedImageItem, ImageGenService, ImageProviderKind, InpaintInput, Instant,
};
use base64::Engine as _;

impl ImageGenService {
    /// 局部重绘仅由 SD WebUI 或 ComfyUI 执行。
    #[cfg(test)]
    pub async fn inpaint_slot(&self, input: InpaintInput) -> Result<GenerateResult, String> {
        let job = self.start_job(input.job_id.as_deref(), None)?;
        self.inpaint_slot_at(input, self.config_snapshot(), job)
            .await
    }

    pub(crate) async fn inpaint_slot_at(
        &self,
        input: InpaintInput,
        cfg: std::sync::Arc<super::ImageGenConfig>,
        job: super::ImageJob,
    ) -> Result<GenerateResult, String> {
        job.check()?;
        let profile = match input.profile_id.as_deref().map(str::trim) {
            Some(id) if !id.is_empty() => cfg.profiles.iter().find(|p| p.id == id),
            _ => cfg.active_profile(),
        }
        .cloned()
        .ok_or_else(|| "所选重绘引擎已不存在，请重新选择。".to_string())?;
        if !matches!(
            profile.provider,
            ImageProviderKind::SdWebui | ImageProviderKind::Comfyui
        ) {
            return Err(
                "局部涂抹重绘 (Inpaint) 仅支持 SD WebUI / Forge 与 ComfyUI 引擎".to_string(),
            );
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

        let before = self
            .sessions
            .get_message(&input.session_id, input.message_id)
            .ok_or("未找到需要重绘的消息。")?;
        job.check_message(&before)?;
        super::validate_branch(&before, None, Some(&input.slot_id))?;
        let stamp = super::message_digest(&before);
        let _permit = job.acquire(self.current_semaphore()).await?;

        if !std::sync::Arc::ptr_eq(&cfg, &self.config_snapshot())
            || !self
                .sessions
                .get_message(&input.session_id, input.message_id)
                .is_some_and(|m| {
                    super::message_digest(&m) == stamp
                        && super::validate_branch(&m, None, Some(&input.slot_id)).is_ok()
                })
        {
            return Err("原消息或配置已变化，请重新发起重绘。".into());
        }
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

        job.check()?;
        let out = dispatch_generate(&profile, &req, &cfg.display, job.receiver()).await?;

        let saved = self
            .images
            .save("inpaint", &out.mime, &out.bytes)
            .map_err(|_| "图片已生成，但本地保存失败。请核对服务商记录和费用。")?;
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

        let target = super::MessageTarget {
            session_id: input.session_id,
            message_id: input.message_id,
            created_at: before.created_at,
            content_digest: stamp,
            slot_id: input.slot_id.clone(),
            swipe_index: current_swipe_index(&before.extra),
            anchor_text: None,
            position: cfg.display.layout.clone(),
        };
        let slots = self.append_item_to_message(&target, &item)?;

        Ok(GenerateResult {
            job_id: job.id().to_string(),
            slot_id: input.slot_id,
            item,
            slots,
            routed_by_policy: false,
        })
    }
}
