// 生图系统配置与数据契约（A + B + C 统一 Schema）。
//
// 持久化至 DATA_DIR/image_gen.json（原子写），所有 Profile 的 api_key 落盘前走
// secret_store::protect 加密，读取时 unprotect 解密；对外输出给前端的配置视图一律
// 脱敏（不回传明文 Key，仅置 has_api_key + 掩码占位），更新时若前端回传空串或掩码则
// 自动沿用既有明文 Key。
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

use crate::services::secret_store;
use crate::utils::fs_atomic::write_atomic;

pub const CONFIG_FILE_NAME: &str = "image_gen.json";
pub const API_KEY_MASK: &str = "********";
pub const MAX_CONCURRENCY_LIMIT: usize = 6;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ImageProviderKind {
    OpenaiCompat,
    GeminiNative,
    Novelai,
    SdWebui,
    Comfyui,
}

impl Default for ImageProviderKind {
    fn default() -> Self {
        Self::OpenaiCompat
    }
}

impl ImageProviderKind {
    /// 是否默认偏向 Danbooru Tag 方言（NAI / SD / ComfyUI 偏 Tag；OpenAI / Gemini 偏自然语言）
    pub fn prefers_danbooru_tags(&self) -> bool {
        matches!(self, Self::Novelai | Self::SdWebui | Self::Comfyui)
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OpenaiCompat => "openai_compat",
            Self::GeminiNative => "gemini_native",
            Self::Novelai => "novelai",
            Self::SdWebui => "sd_webui",
            Self::Comfyui => "comfyui",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageGenProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub provider: ImageProviderKind,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub has_api_key: bool,
    #[serde(default)]
    pub model: String,
    #[serde(default = "default_width")]
    pub width: u32,
    #[serde(default = "default_height")]
    pub height: u32,
    /// 分辨率档位：fast (~0.7x 提速) / standard (1.0x 标准) / hd (~1.25x 高清) / custom (按 width×height 固定像素)
    #[serde(default = "default_resolution_preset")]
    pub resolution_preset: String,
    #[serde(default = "default_steps")]
    pub steps: u32,
    #[serde(default = "default_cfg_scale")]
    pub cfg_scale: f32,
    #[serde(default)]
    pub sampler: String,
    #[serde(default)]
    pub scheduler: String,
    /// OpenAI 兼容端点失败时自动熔断回退到 /chat/completions 提取图像
    #[serde(default = "default_true")]
    pub openai_fallback_chat: bool,
    /// OpenAI 兼容端点启用参考图时自动走 /images/edits（携带 images[] 与 <image1> 标记）
    #[serde(default)]
    pub openai_use_edits_with_refs: bool,
    /// 单次生图请求超时秒数（30..=900；排队型公益站推荐 660 秒防高峰期误掐断）
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
    /// Gemini 原生生图尺寸档位（1K / 2K / 4K）
    #[serde(default = "default_gemini_size")]
    pub gemini_image_size: String,
    /// Gemini 原生生图启用参考图锁脸（携带 Tab 4 已启用参考图走 inlineData）
    #[serde(default = "default_true")]
    pub gemini_use_refs: bool,
    /// NovelAI 模型代际（v3 / v4 / v4.5 / v5）
    #[serde(default = "default_nai_version")]
    pub nai_version: String,
    #[serde(default)]
    pub nai_smea: bool,
    #[serde(default)]
    pub nai_smea_dyn: bool,
    #[serde(default = "default_true")]
    pub nai_quality_toggle: bool,
    #[serde(default)]
    pub nai_uc_preset: u8,
    #[serde(default)]
    pub nai_cfg_rescale: f32,
    /// SD WebUI / Forge Hires.fix
    #[serde(default)]
    pub sd_enable_hr: bool,
    #[serde(default = "default_hr_scale")]
    pub sd_hr_scale: f32,
    #[serde(default)]
    pub sd_hr_upscaler: String,
    #[serde(default = "default_hr_denoising")]
    pub sd_denoising_strength: f32,
    /// ComfyUI 绑定的工作流模板 ID
    #[serde(default)]
    pub comfy_workflow_id: String,
    /// 透传扩展参数（JSON 对象）
    #[serde(default)]
    pub extra: Value,
}

impl Default for ImageGenProfile {
    fn default() -> Self {
        Self {
            id: "default-openai".to_string(),
            name: "OpenAI / 公益站生图".to_string(),
            provider: ImageProviderKind::OpenaiCompat,
            base_url: "https://api.openai.com/v1".to_string(),
            api_key: String::new(),
            has_api_key: false,
            model: "gpt-image-1".to_string(),
            width: default_width(),
            height: default_height(),
            resolution_preset: default_resolution_preset(),
            steps: default_steps(),
            cfg_scale: default_cfg_scale(),
            sampler: "k_euler_ancestral".to_string(),
            scheduler: "karras".to_string(),
            openai_fallback_chat: true,
            openai_use_edits_with_refs: false,
            timeout_secs: default_timeout_secs(),
            gemini_image_size: default_gemini_size(),
            gemini_use_refs: true,
            nai_version: default_nai_version(),
            nai_smea: false,
            nai_smea_dyn: false,
            nai_quality_toggle: true,
            nai_uc_preset: 0,
            nai_cfg_rescale: 0.0,
            sd_enable_hr: false,
            sd_hr_scale: default_hr_scale(),
            sd_hr_upscaler: "Latent".to_string(),
            sd_denoising_strength: default_hr_denoising(),
            comfy_workflow_id: String::new(),
            extra: Value::Object(Default::default()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptDirectorConfig {
    /// 是否启用副 API 析图导演（开启后按钮配图与自动配图会先经副 API 提炼场景与提示词）
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 主模型每次回复完成后自动析图配图（默认关闭，由用户显式开启）
    #[serde(default)]
    pub auto_after_reply: bool,
    /// 复用连接池里的连接 ID（空串 = 使用当前默认聊天连接）
    #[serde(default)]
    pub connection_id: String,
    /// 可选覆盖模型名（空串 = 沿用连接默认模型）
    #[serde(default)]
    pub model_override: String,
    /// ToolCall 包装模式：把剧情通过工具调用语义包装，降低反代审查误杀率
    #[serde(default)]
    pub use_tool_call_wrap: bool,
    /// 目标提示词方言：auto / natural / danbooru
    #[serde(default = "default_dialect")]
    pub target_dialect: String,
    /// 每轮自动配图最多几张（1..=4）
    #[serde(default = "default_max_images_per_turn")]
    pub max_images_per_turn: usize,
    /// 自定义副 API 导演系统提示词（空串 = 使用内置精调模板）
    #[serde(default)]
    pub system_prompt_override: String,
}

impl Default for PromptDirectorConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_after_reply: false,
            connection_id: String::new(),
            model_override: String::new(),
            use_tool_call_wrap: false,
            target_dialect: default_dialect(),
            max_images_per_turn: default_max_images_per_turn(),
            system_prompt_override: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagRulesConfig {
    /// 识别 <images>...</images>（智绘姬 / 电影大师系）
    #[serde(default = "default_true")]
    pub parse_images_tag: bool,
    /// 识别 image###正向|负向###（Starlight 系）
    #[serde(default = "default_true")]
    pub parse_starlight_tag: bool,
    /// 识别 [ILLUST: 自然语言描述 | Danbooru Tags]（V.Canvas 双语负载）
    #[serde(default = "default_true")]
    pub parse_illust_tag: bool,
    /// 可选自定义正则（需含 1 个捕获组表示提示词）
    #[serde(default)]
    pub custom_regex: String,
    /// 发送历史上下文给主模型前自动剥离生图标签（省 Token、防复读）
    #[serde(default = "default_true")]
    pub strip_from_context: bool,
    /// 检测到主模型输出的内联生图标签后自动出图
    #[serde(default = "default_true")]
    pub auto_generate_inline_tags: bool,
}

impl Default for TagRulesConfig {
    fn default() -> Self {
        Self {
            parse_images_tag: true,
            parse_starlight_tag: true,
            parse_illust_tag: true,
            custom_regex: String::new(),
            strip_from_context: true,
            auto_generate_inline_tags: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutePolicyConfig {
    /// 启用 SFW / NSFW 智能分流路由
    #[serde(default)]
    pub enabled: bool,
    /// SFW 日常/风景走哪套引擎 Profile（空串 = 走当前激活 Profile）
    #[serde(default)]
    pub sfw_profile_id: String,
    /// NSFW 敏感场景走哪套引擎 Profile（空串 = 走当前激活 Profile）
    #[serde(default)]
    pub nsfw_profile_id: String,
    /// 附加敏感词兜底列表（逗号分隔；副 API 未分级或直画时触发）
    #[serde(default = "default_nsfw_keywords")]
    pub nsfw_keywords: String,
}

impl Default for RoutePolicyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            sfw_profile_id: String::new(),
            nsfw_profile_id: String::new(),
            nsfw_keywords: default_nsfw_keywords(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StylePreset {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub suffix: String,
    #[serde(default)]
    pub negative: String,
    #[serde(default)]
    pub aspect_override: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterOutfit {
    pub name: String,
    #[serde(default)]
    pub tags: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterDnaEntry {
    pub id: String,
    /// 角色主名（@角色名 匹配键）
    pub name: String,
    /// 别名列表（用于多称呼匹配）
    #[serde(default)]
    pub aliases: Vec<String>,
    /// 可选绑定角色卡 ID（空 = 全局可用）
    #[serde(default)]
    pub character_id: String,
    /// 永久体征（发色/瞳色/脸型/特征等）
    #[serde(default)]
    pub permanent_tags: String,
    /// 多套服装预设（#服装名 或默认生效服装）
    #[serde(default)]
    pub outfits: Vec<CharacterOutfit>,
    /// 当前默认穿着的服装名
    #[serde(default)]
    pub active_outfit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NaiVibeItem {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// .naiv4vibe 里的 base64 编码体或参考图 data URL
    #[serde(default)]
    pub encoding: String,
    #[serde(default = "default_vibe_strength")]
    pub strength: f32,
    #[serde(default = "default_vibe_info")]
    pub information_extracted: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NaiVibeGroup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub items: Vec<NaiVibeItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NaiReferenceItem {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 已落盘的图像 ID（DATA_DIR/images/{image_id}）
    #[serde(default)]
    pub image_id: String,
    /// character | style | character_and_style | outfit
    #[serde(default = "default_nai_ref_type")]
    pub ref_type: String,
    #[serde(default = "default_nai_ref_strength")]
    pub strength: f32,
    #[serde(default)]
    pub prefer_same_outfit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComfyNodeBindings {
    #[serde(default)]
    pub positive_node: String,
    #[serde(default)]
    pub positive_field: String,
    #[serde(default)]
    pub negative_node: String,
    #[serde(default)]
    pub negative_field: String,
    #[serde(default)]
    pub width_node: String,
    #[serde(default)]
    pub width_field: String,
    #[serde(default)]
    pub height_node: String,
    #[serde(default)]
    pub height_field: String,
    #[serde(default)]
    pub seed_node: String,
    #[serde(default)]
    pub seed_field: String,
    #[serde(default)]
    pub steps_node: String,
    #[serde(default)]
    pub steps_field: String,
    #[serde(default)]
    pub cfg_node: String,
    #[serde(default)]
    pub cfg_field: String,
    #[serde(default)]
    pub image_node: String,
    #[serde(default)]
    pub image_field: String,
    #[serde(default)]
    pub mask_node: String,
    #[serde(default)]
    pub mask_field: String,
    #[serde(default)]
    pub denoise_node: String,
    #[serde(default)]
    pub denoise_field: String,
}

impl Default for ComfyNodeBindings {
    fn default() -> Self {
        Self {
            positive_node: String::new(),
            positive_field: "text".to_string(),
            negative_node: String::new(),
            negative_field: "text".to_string(),
            width_node: String::new(),
            width_field: "width".to_string(),
            height_node: String::new(),
            height_field: "height".to_string(),
            seed_node: String::new(),
            seed_field: "seed".to_string(),
            steps_node: String::new(),
            steps_field: "steps".to_string(),
            cfg_node: String::new(),
            cfg_field: "cfg".to_string(),
            image_node: String::new(),
            image_field: "image".to_string(),
            mask_node: String::new(),
            mask_field: "image".to_string(),
            denoise_node: String::new(),
            denoise_field: "denoise".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComfyWorkflowTemplate {
    pub id: String,
    pub name: String,
    /// ComfyUI API Format JSON 字符串
    pub workflow_json: String,
    #[serde(default)]
    pub bindings: ComfyNodeBindings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageDisplayConfig {
    /// inline（段落内联）| bottom（楼层底部）
    #[serde(default = "default_layout")]
    pub layout: String,
    /// 默认画幅比例：2:3 | 3:2 | 1:1 | 16:9 | 9:16 | 4:3 | 3:4
    #[serde(default = "default_aspect")]
    pub default_aspect: String,
    /// 落盘格式：original | png | jpeg | webp
    #[serde(default = "default_output_format")]
    pub output_format: String,
    #[serde(default = "default_jpeg_quality")]
    pub jpeg_quality: u8,
    #[serde(default = "default_max_concurrency")]
    pub max_concurrency: usize,
    /// NovelAI 扣 Anlas 前二次确认
    #[serde(default = "default_true")]
    pub confirm_anlas_spend: bool,
    /// 画廊默认开启隐私模糊
    #[serde(default)]
    pub privacy_blur_default: bool,
    /// 插图下方展示简短图注（尤其适配纸质书页主题）
    #[serde(default = "default_true")]
    pub show_caption: bool,
}

impl Default for ImageDisplayConfig {
    fn default() -> Self {
        Self {
            layout: default_layout(),
            default_aspect: default_aspect(),
            output_format: default_output_format(),
            jpeg_quality: default_jpeg_quality(),
            max_concurrency: default_max_concurrency(),
            confirm_anlas_spend: true,
            privacy_blur_default: false,
            show_caption: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageGenConfig {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_profile_id")]
    pub active_profile_id: String,
    #[serde(default = "default_profiles")]
    pub profiles: Vec<ImageGenProfile>,
    #[serde(default)]
    pub director: PromptDirectorConfig,
    #[serde(default)]
    pub tag_rules: TagRulesConfig,
    #[serde(default)]
    pub routing: RoutePolicyConfig,
    #[serde(default = "default_style_presets")]
    pub style_presets: Vec<StylePreset>,
    #[serde(default)]
    pub active_style_id: Option<String>,
    #[serde(default)]
    pub character_dna: Vec<CharacterDnaEntry>,
    #[serde(default)]
    pub nai_vibes: Vec<NaiVibeGroup>,
    #[serde(default)]
    pub active_vibe_group_id: Option<String>,
    #[serde(default)]
    pub nai_references: Vec<NaiReferenceItem>,
    #[serde(default)]
    pub comfy_workflows: Vec<ComfyWorkflowTemplate>,
    #[serde(default)]
    pub display: ImageDisplayConfig,
}

impl Default for ImageGenConfig {
    fn default() -> Self {
        Self {
            version: default_version(),
            enabled: false,
            active_profile_id: default_profile_id(),
            profiles: default_profiles(),
            director: PromptDirectorConfig::default(),
            tag_rules: TagRulesConfig::default(),
            routing: RoutePolicyConfig::default(),
            style_presets: default_style_presets(),
            active_style_id: Some("style-anime-clear".to_string()),
            character_dna: Vec::new(),
            nai_vibes: Vec::new(),
            active_vibe_group_id: None,
            nai_references: Vec::new(),
            comfy_workflows: Vec::new(),
            display: ImageDisplayConfig::default(),
        }
    }
}

impl ImageGenConfig {
    pub fn config_path(data_dir: &Path) -> PathBuf {
        data_dir.join(CONFIG_FILE_NAME)
    }

    /// 从 DATA_DIR/image_gen.json 加载并解密 API Key；缺失或损坏时回退默认配置。
    pub fn load(data_dir: &Path) -> Self {
        let path = Self::config_path(data_dir);
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        let Ok(mut cfg) = serde_json::from_str::<ImageGenConfig>(&raw) else {
            tracing::warn!(path = %path.display(), "image_gen.json 解析失败，已回退默认配置");
            return Self::default();
        };
        let mut needs_migrate = false;
        for p in &mut cfg.profiles {
            if p.name == "OpenAI / 中转站生图" {
                p.name = "OpenAI / 公益站生图".to_string();
                needs_migrate = true;
            } else if p.name == "新 OpenAI / 中转" {
                p.name = "新 OpenAI / 公益站".to_string();
                needs_migrate = true;
            }
            if !p.api_key.is_empty() {
                if !p.api_key.starts_with("enc:v1:") && !p.api_key.starts_with("plain:v1:") {
                    needs_migrate = true;
                }
                let plain = secret_store::unprotect(&p.api_key);
                p.has_api_key = !plain.trim().is_empty();
                p.api_key = plain;
            } else {
                p.has_api_key = false;
            }
        }
        cfg.sanitize();
        if needs_migrate {
            let _ = cfg.save(data_dir);
        }
        cfg
    }

    /// 规范化字段边界（防止非法并发数/尺寸/质量值）。
    pub fn sanitize(&mut self) {
        if self.profiles.is_empty() {
            self.profiles = default_profiles();
        }
        if !self.profiles.iter().any(|p| p.id == self.active_profile_id) {
            self.active_profile_id = self.profiles[0].id.clone();
        }
        for p in &mut self.profiles {
            p.width = p.width.clamp(256, 4096);
            p.height = p.height.clamp(256, 4096);
            p.steps = p.steps.clamp(1, 150);
            p.cfg_scale = p.cfg_scale.clamp(0.0, 30.0);
            p.timeout_secs = p.timeout_secs.clamp(30, 900);
            p.has_api_key = !p.api_key.trim().is_empty();
        }
        self.director.max_images_per_turn = self.director.max_images_per_turn.clamp(1, 4);
        if !matches!(
            self.director.target_dialect.as_str(),
            "auto" | "natural" | "danbooru"
        ) {
            self.director.target_dialect = default_dialect();
        }
        self.display.max_concurrency = self
            .display
            .max_concurrency
            .clamp(1, MAX_CONCURRENCY_LIMIT);
        self.display.jpeg_quality = self.display.jpeg_quality.clamp(50, 100);
        if !matches!(self.display.layout.as_str(), "inline" | "bottom") {
            self.display.layout = default_layout();
        }
        if !matches!(
            self.display.output_format.as_str(),
            "original" | "png" | "jpeg" | "webp"
        ) {
            self.display.output_format = default_output_format();
        }
    }

    /// 合并前端提交的新配置：凡前端传空串或掩码的 api_key，保留磁盘既有明文密钥。
    pub fn merge_from_client(mut incoming: ImageGenConfig, existing: &ImageGenConfig) -> Self {
        for p in &mut incoming.profiles {
            let trimmed = p.api_key.trim();
            if trimmed.is_empty() || trimmed == API_KEY_MASK {
                if let Some(old) = existing.profiles.iter().find(|o| o.id == p.id) {
                    if p.has_api_key || trimmed == API_KEY_MASK {
                        p.api_key = old.api_key.clone();
                    } else {
                        p.api_key.clear();
                    }
                } else {
                    p.api_key.clear();
                }
            }
            p.has_api_key = !p.api_key.trim().is_empty();
        }
        incoming.sanitize();
        incoming
    }

    /// 加密 API Key 后原子落盘。
    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        let mut to_disk = self.clone();
        to_disk.sanitize();
        for p in &mut to_disk.profiles {
            if !p.api_key.trim().is_empty() {
                p.api_key = secret_store::protect(&p.api_key)
                    .map_err(|e| format!("生图密钥加密失败: {e}"))?;
                p.has_api_key = true;
            } else {
                p.api_key.clear();
                p.has_api_key = false;
            }
        }
        let body = serde_json::to_string_pretty(&to_disk)
            .map_err(|e| format!("序列化生图配置失败: {e}"))?;
        write_atomic(&Self::config_path(data_dir), body.as_bytes())
            .map_err(|e| format!("写入 image_gen.json 失败: {e}"))
    }

    /// 产出面向前端的脱敏配置（绝不回传明文 Key）。
    pub fn to_public_view(&self) -> Self {
        let mut view = self.clone();
        for p in &mut view.profiles {
            p.has_api_key = !p.api_key.trim().is_empty();
            p.api_key = if p.has_api_key {
                API_KEY_MASK.to_string()
            } else {
                String::new()
            };
        }
        view
    }

    pub fn active_profile(&self) -> Option<&ImageGenProfile> {
        self.profiles
            .iter()
            .find(|p| p.id == self.active_profile_id)
            .or_else(|| self.profiles.first())
    }

    pub fn profile_by_id(&self, id: &str) -> Option<&ImageGenProfile> {
        if id.trim().is_empty() {
            return self.active_profile();
        }
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .or_else(|| self.active_profile())
    }

    pub fn active_style(&self) -> Option<&StylePreset> {
        let id = self.active_style_id.as_deref()?;
        self.style_presets.iter().find(|s| s.id == id)
    }
}

// ---------- 消息 extra.generated_images 结构 ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedImageItem {
    pub id: String,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub aspect: String,
    pub prompt: String,
    #[serde(default)]
    pub negative_prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_scene: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    pub provider: String,
    pub model: String,
    pub seed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<String>,
    pub elapsed_ms: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedImageSlot {
    pub slot_id: String,
    #[serde(default)]
    pub swipe_index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor_text: Option<String>,
    #[serde(default = "default_layout")]
    pub position: String,
    #[serde(default)]
    pub active_index: usize,
    #[serde(default)]
    pub items: Vec<GeneratedImageItem>,
}

// ---------- 默认工厂 ----------

fn default_version() -> u32 {
    1
}
fn default_width() -> u32 {
    832
}
fn default_height() -> u32 {
    1216
}
fn default_resolution_preset() -> String {
    "standard".to_string()
}
fn default_steps() -> u32 {
    28
}
fn default_cfg_scale() -> f32 {
    5.5
}
fn default_true() -> bool {
    true
}
fn default_timeout_secs() -> u64 {
    660
}
fn default_gemini_size() -> String {
    "1K".to_string()
}
fn default_nai_version() -> String {
    "v4.5".to_string()
}
fn default_hr_scale() -> f32 {
    1.5
}
fn default_hr_denoising() -> f32 {
    0.55
}
fn default_dialect() -> String {
    "auto".to_string()
}
fn default_max_images_per_turn() -> usize {
    2
}
fn default_layout() -> String {
    "inline".to_string()
}
fn default_aspect() -> String {
    "2:3".to_string()
}
fn default_output_format() -> String {
    "original".to_string()
}
fn default_jpeg_quality() -> u8 {
    92
}
fn default_max_concurrency() -> usize {
    2
}
fn default_vibe_strength() -> f32 {
    0.6
}
fn default_vibe_info() -> f32 {
    1.0
}
fn default_nai_ref_type() -> String {
    "character".to_string()
}
fn default_nai_ref_strength() -> f32 {
    0.8
}
fn default_profile_id() -> String {
    "default-openai".to_string()
}
fn default_nsfw_keywords() -> String {
    "nsfw, nude, naked, sex, explicit, erotic, uncensored, 裸体, 情色, 亲热, 床戏".to_string()
}

fn default_profiles() -> Vec<ImageGenProfile> {
    vec![
        ImageGenProfile::default(),
        ImageGenProfile {
            id: "default-gemini".to_string(),
            name: "Gemini 原生生图".to_string(),
            provider: ImageProviderKind::GeminiNative,
            base_url: "https://generativelanguage.googleapis.com".to_string(),
            model: "gemini-2.5-flash-image-preview".to_string(),
            ..ImageGenProfile::default()
        },
        ImageGenProfile {
            id: "default-novelai".to_string(),
            name: "NovelAI V4.5".to_string(),
            provider: ImageProviderKind::Novelai,
            base_url: "https://image.novelai.net".to_string(),
            model: "nai-diffusion-4-5-full".to_string(),
            nai_version: "v4.5".to_string(),
            sampler: "k_euler_ancestral".to_string(),
            scheduler: "karras".to_string(),
            ..ImageGenProfile::default()
        },
        ImageGenProfile {
            id: "default-sd".to_string(),
            name: "SD WebUI / 本地 NPU".to_string(),
            provider: ImageProviderKind::SdWebui,
            base_url: "http://127.0.0.1:7860".to_string(),
            model: String::new(),
            sampler: "DPM++ 2M".to_string(),
            scheduler: "Karras".to_string(),
            cfg_scale: 7.0,
            ..ImageGenProfile::default()
        },
        ImageGenProfile {
            id: "default-comfy".to_string(),
            name: "ComfyUI 工作流".to_string(),
            provider: ImageProviderKind::Comfyui,
            base_url: "http://127.0.0.1:8188".to_string(),
            model: String::new(),
            ..ImageGenProfile::default()
        },
    ]
}

pub fn default_style_presets() -> Vec<StylePreset> {
    vec![
        StylePreset {
            id: "style-anime-clear".to_string(),
            name: "清透日系立绘（Galgame / 轻小说）".to_string(),
            description: "干净通透的日系二次元上色与细线条，不含闭眼/暗调冲突词".to_string(),
            prefix: "masterpiece, best quality, very aesthetic, absurdres, newest, anime coloring, clean lineart, delicate shading".to_string(),
            suffix: "luminous highlights, high resolution".to_string(),
            negative: "lowres, bad anatomy, bad hands, text, error, missing fingers, extra digit, fewer digits, cropped, worst quality, low quality, jpeg artifacts, watermark, signature, blurry, 3d, realistic".to_string(),
            aspect_override: String::new(),
        },
        StylePreset {
            id: "style-anime-painterly".to_string(),
            name: "厚涂幻想插画（精雕光影）".to_string(),
            description: "精致半厚涂笔触与饱满色彩层次，适合奇幻/史诗剧情".to_string(),
            prefix: "masterpiece, best quality, very aesthetic, absurdres, newest, semi-impasto, painterly anime illustration, intricate details".to_string(),
            suffix: "rich color harmony, refined texture".to_string(),
            negative: "lowres, bad anatomy, bad hands, text, error, worst quality, low quality, jpeg artifacts, watermark, signature, flat color, messy".to_string(),
            aspect_override: String::new(),
        },
        StylePreset {
            id: "style-anima-artist".to_string(),
            name: "二次元画师串模板（Anima / Illustrious / NAI）".to_string(),
            description: "可在前置词末尾直接追加 @画师名（Anima）或 by artist_name（Illustrious/NAI）".to_string(),
            prefix: "masterpiece, best quality, very aesthetic, absurdres, newest".to_string(),
            suffix: "highres".to_string(),
            negative: "lowres, bad anatomy, bad hands, text, error, missing fingers, extra digit, worst quality, low quality, jpeg artifacts, watermark, signature".to_string(),
            aspect_override: String::new(),
        },
        StylePreset {
            id: "style-watercolor-book".to_string(),
            name: "水彩手绘书页".to_string(),
            description: "柔和纸纹与淡彩光晕，绝配「纸质书页」主题".to_string(),
            prefix: "masterpiece, best quality, newest, watercolor (medium), delicate ink lineart, soft pastel palette, storybook illustration".to_string(),
            suffix: "hand-painted texture, gentle brushwork".to_string(),
            negative: "3d render, photorealistic, harsh neon, watermark, text, blurry, deformed, worst quality".to_string(),
            aspect_override: String::new(),
        },
        StylePreset {
            id: "style-photoreal".to_string(),
            name: "胶片写实摄影".to_string(),
            description: "35mm 电影胶片颗粒、自然光人像（写实/2.5D 模型用）".to_string(),
            prefix: "35mm film photography, natural lighting, authentic skin texture, raw photo".to_string(),
            suffix: "subtle film grain, sharp focus".to_string(),
            negative: "cartoon, anime, illustration, painting, plastic skin, watermark, text, deformed".to_string(),
            aspect_override: String::new(),
        },
        StylePreset {
            id: "style-none".to_string(),
            name: "纯净原词（不叠加画风）".to_string(),
            description: "完全按提示词直出，不追加前后缀".to_string(),
            prefix: String::new(),
            suffix: String::new(),
            negative: String::new(),
            aspect_override: String::new(),
        },
    ]
}
