// 多角色情感 TTS 语音朗读服务（Phase 3.2）：
// - 适配 4 类模式：OpenAI 兼容 /v1/audio/speech（CosyVoice2/Fish Audio/Kokoro/公益站）、
//   GPT-SoVITS HTTP API、IndexTTS2 HTTP API、以及零配置本机系统语音（browser_tts）
// - 支持旁白默认音色 + 按角色名绑定专属音色，自动剥离 <think>/MVU/标签并按引号拆段
// - 音频结果按 SHA-256 落盘缓存在 DATA_DIR/tts_cache/，二次点击离线秒播
use crate::services::secret_store;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

const FILE_NAME: &str = "tts.json";
const CACHE_DIR_NAME: &str = "tts_cache";
const API_KEY_MASK: &str = "••••••••";
const MAX_CACHE_FILES: usize = 200;
const MAX_SEGMENTS: usize = 24;

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TtsProviderKind {
    #[default]
    OpenaiCompat,
    GptSovits,
    Indextts2,
    BrowserTts,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TtsVoiceBinding {
    pub id: String,
    pub character_name: String,
    #[serde(default)]
    pub voice: String,
    #[serde(default)]
    pub ref_audio_path: String,
    #[serde(default)]
    pub prompt_text: String,
    #[serde(default = "default_speed")]
    pub speed: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TtsConfig {
    /// 主开关（关闭时聊天消息底栏完全不显示朗读按钮，零界面干扰）
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub provider: TtsProviderKind,
    #[serde(default = "default_base_url")]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub has_api_key: bool,
    #[serde(default = "default_model")]
    pub model: String,
    /// 旁白默认音色
    #[serde(default = "default_narrator_voice")]
    pub narrator_voice: String,
    /// 未单独绑定的角色对话默认音色
    #[serde(default = "default_dialogue_voice")]
    pub default_dialogue_voice: String,
    /// 仅朗读引号内的角色对白（跳过旁白动作描写）
    #[serde(default)]
    pub dialogue_only: bool,
    /// 助手回复完成后自动朗读（手机戴耳机沉浸听剧模式）
    #[serde(default)]
    pub auto_play: bool,
    /// 语速倍率 0.5..=2.0
    #[serde(default = "default_speed")]
    pub speed: f32,
    /// GPT-SoVITS 文本语言（zh / en / ja / auto）
    #[serde(default = "default_lang")]
    pub text_lang: String,
    /// 按角色名绑定的专属音色列表
    #[serde(default)]
    pub character_voices: Vec<TtsVoiceBinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TtsSegmentPlan {
    pub index: usize,
    pub text: String,
    pub speaker: String,
    pub is_dialogue: bool,
    pub voice: String,
    pub ref_audio_path: String,
    pub prompt_text: String,
    pub speed: f32,
}

fn default_base_url() -> String {
    "https://api.openai.com/v1".to_string()
}

fn default_model() -> String {
    "tts-1".to_string()
}

fn default_narrator_voice() -> String {
    "alloy".to_string()
}

fn default_dialogue_voice() -> String {
    "nova".to_string()
}

fn default_speed() -> f32 {
    1.0
}

fn default_lang() -> String {
    "zh".to_string()
}

impl Default for TtsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: TtsProviderKind::OpenaiCompat,
            base_url: default_base_url(),
            api_key: String::new(),
            has_api_key: false,
            model: default_model(),
            narrator_voice: default_narrator_voice(),
            default_dialogue_voice: default_dialogue_voice(),
            dialogue_only: false,
            auto_play: false,
            speed: default_speed(),
            text_lang: default_lang(),
            character_voices: Vec::new(),
        }
    }
}

impl TtsConfig {
    pub fn to_public_view(&self) -> Self {
        let mut out = self.clone();
        out.has_api_key = !self.api_key.trim().is_empty();
        out.api_key = if out.has_api_key {
            API_KEY_MASK.to_string()
        } else {
            String::new()
        };
        out
    }

    pub fn sanitize(&mut self) {
        self.base_url = self.base_url.trim().trim_end_matches('/').to_string();
        self.model = self.model.trim().to_string();
        self.narrator_voice = self.narrator_voice.trim().to_string();
        self.default_dialogue_voice = self.default_dialogue_voice.trim().to_string();
        self.speed = self.speed.clamp(0.5, 2.0);
        if self.text_lang.trim().is_empty() {
            self.text_lang = default_lang();
        }
        self.has_api_key = !self.api_key.trim().is_empty();
        for b in &mut self.character_voices {
            b.character_name = b.character_name.trim().to_string();
            b.voice = b.voice.trim().to_string();
            b.ref_audio_path = b.ref_audio_path.trim().to_string();
            b.prompt_text = b.prompt_text.trim().to_string();
            b.speed = b.speed.clamp(0.5, 2.0);
        }
        self.character_voices
            .retain(|b| !b.character_name.is_empty());
    }

    pub fn merge_from_client(mut incoming: TtsConfig, existing: &TtsConfig) -> Self {
        let trimmed = incoming.api_key.trim();
        if trimmed.is_empty() || trimmed == API_KEY_MASK {
            if incoming.has_api_key || trimmed == API_KEY_MASK {
                incoming.api_key = existing.api_key.clone();
            } else {
                incoming.api_key.clear();
            }
        }
        incoming.sanitize();
        incoming
    }
}

/// 剥离思考块、变量块、代码块、图片标签与 Markdown 符号，只保留可朗读自然语言。
pub fn strip_non_spoken(raw: &str) -> String {
    static RE_THINK: OnceLock<Regex> = OnceLock::new();
    static RE_UPDATE: OnceLock<Regex> = OnceLock::new();
    static RE_CODE: OnceLock<Regex> = OnceLock::new();
    static RE_IMG_TAG: OnceLock<Regex> = OnceLock::new();
    static RE_HTML: OnceLock<Regex> = OnceLock::new();
    static RE_MD_LINK: OnceLock<Regex> = OnceLock::new();

    let re_think = RE_THINK.get_or_init(|| {
        Regex::new(r"(?is)<think>.*?</think>").unwrap_or_else(|_| unreachable!("static regex"))
    });
    let re_update = RE_UPDATE.get_or_init(|| {
        Regex::new(r"(?is)<UpdateVariable>.*?</UpdateVariable>")
            .unwrap_or_else(|_| unreachable!("static regex"))
    });
    let re_code = RE_CODE.get_or_init(|| {
        Regex::new(r"(?s)```.*?```").unwrap_or_else(|_| unreachable!("static regex"))
    });
    let re_img = RE_IMG_TAG.get_or_init(|| {
        Regex::new(r"(?is)\[\s*(?:image|img|画图|插画)\s*:[^\]]*\]")
            .unwrap_or_else(|_| unreachable!("static regex"))
    });
    let re_html = RE_HTML.get_or_init(|| {
        Regex::new(r"(?s)<[^>]+>").unwrap_or_else(|_| unreachable!("static regex"))
    });
    let re_md_link = RE_MD_LINK.get_or_init(|| {
        Regex::new(r"!?\[([^\]]*)\]\([^)]+\)").unwrap_or_else(|_| unreachable!("static regex"))
    });

    let s = re_think.replace_all(raw, "");
    let s = re_update.replace_all(&s, "");
    let s = re_code.replace_all(&s, "");
    let s = re_img.replace_all(&s, "");
    let s = re_md_link.replace_all(&s, "$1");
    let s = re_html.replace_all(&s, "");
    s.replace(['*', '_', '~', '`', '#'], "")
        .replace("\r\n", "\n")
        .trim()
        .to_string()
}

fn resolve_binding<'a>(cfg: &'a TtsConfig, name: &str) -> Option<&'a TtsVoiceBinding> {
    let target = name.trim();
    if target.is_empty() {
        return None;
    }
    cfg.character_voices
        .iter()
        .find(|b| b.character_name.eq_ignore_ascii_case(target))
}

fn has_spoken_chars(s: &str) -> bool {
    s.chars()
        .any(|c| c.is_alphanumeric() || ('\u{4e00}'..='\u{9fff}').contains(&c))
}

/// 将正文按中英文引号拆分为「旁白 / 对白」交替片段，并按角色绑定音色。
pub fn segment_for_tts(
    cfg: &TtsConfig,
    raw_text: &str,
    character_name_hint: Option<&str>,
    voice_override: Option<&str>,
    dialogue_only_override: Option<bool>,
) -> Vec<TtsSegmentPlan> {
    static RE_QUOTE: OnceLock<Regex> = OnceLock::new();
    let re_quote = RE_QUOTE.get_or_init(|| {
        Regex::new(r#"“([^”]+)”|「([^」]+)」|『([^』]+)』|"([^"]+)""#)
            .unwrap_or_else(|_| unreachable!("static regex"))
    });

    let clean = strip_non_spoken(raw_text);
    if clean.is_empty() {
        return Vec::new();
    }

    let dialogue_only = dialogue_only_override.unwrap_or(cfg.dialogue_only);
    let default_char = character_name_hint.unwrap_or("").trim();
    let override_v = voice_override.map(str::trim).filter(|s| !s.is_empty());

    let mut raw_pieces: Vec<(bool, String, String)> = Vec::new();
    let mut cursor = 0usize;

    for cap in re_quote.captures_iter(&clean) {
        let Some(m) = cap.get(0) else {
            continue;
        };
        if m.start() > cursor {
            let narr = clean[cursor..m.start()].trim();
            if !dialogue_only && has_spoken_chars(narr) {
                raw_pieces.push((false, "旁白".to_string(), narr.to_string()));
            }
        }
        let quoted = cap
            .get(1)
            .or_else(|| cap.get(2))
            .or_else(|| cap.get(3))
            .or_else(|| cap.get(4))
            .map(|x| x.as_str().trim())
            .unwrap_or("");
        if has_spoken_chars(quoted) {
            // 优先匹配引号前最近出现的绑定角色名，否则用当前角色卡名
            let prefix_slice = &clean[cursor..m.start()];
            let mut speaker = default_char.to_string();
            for b in &cfg.character_voices {
                if !b.character_name.is_empty() && prefix_slice.contains(&b.character_name) {
                    speaker = b.character_name.clone();
                }
            }
            if speaker.is_empty() {
                speaker = "角色".to_string();
            }
            raw_pieces.push((true, speaker, quoted.to_string()));
        }
        cursor = m.end();
    }

    if cursor < clean.len() {
        let tail = clean[cursor..].trim();
        if !dialogue_only && has_spoken_chars(tail) {
            raw_pieces.push((false, "旁白".to_string(), tail.to_string()));
        }
    }

    // 若开启了仅朗读对白但正文没有引号，兜底朗读全文避免点朗读无声
    if raw_pieces.is_empty() && has_spoken_chars(&clean) {
        raw_pieces.push((
            !default_char.is_empty(),
            if default_char.is_empty() {
                "旁白".to_string()
            } else {
                default_char.to_string()
            },
            clean,
        ));
    }

    let mut out = Vec::new();
    for (idx, (is_dialogue, speaker, text)) in raw_pieces.into_iter().take(MAX_SEGMENTS).enumerate()
    {
        let binding = if is_dialogue {
            resolve_binding(cfg, &speaker)
        } else {
            resolve_binding(cfg, "旁白")
        };
        let voice = if let Some(ov) = override_v {
            ov.to_string()
        } else if let Some(b) = binding.filter(|b| !b.voice.is_empty()) {
            b.voice.clone()
        } else if is_dialogue {
            if cfg.default_dialogue_voice.is_empty() {
                default_dialogue_voice()
            } else {
                cfg.default_dialogue_voice.clone()
            }
        } else if cfg.narrator_voice.is_empty() {
            default_narrator_voice()
        } else {
            cfg.narrator_voice.clone()
        };
        let speed = binding.map(|b| b.speed).unwrap_or(cfg.speed);
        let ref_audio_path = binding
            .map(|b| b.ref_audio_path.clone())
            .unwrap_or_default();
        let prompt_text = binding.map(|b| b.prompt_text.clone()).unwrap_or_default();

        out.push(TtsSegmentPlan {
            index: idx,
            text,
            speaker,
            is_dialogue,
            voice,
            ref_audio_path,
            prompt_text,
            speed,
        });
    }
    out
}

pub fn segment_cache_key(cfg: &TtsConfig, seg: &TtsSegmentPlan) -> String {
    let mut hasher = Sha256::new();
    hasher.update(format!(
        "{:?}|{}|{}|{}|{}|{}|{:.2}|{}",
        cfg.provider,
        cfg.base_url,
        cfg.model,
        seg.voice,
        seg.ref_audio_path,
        seg.prompt_text,
        seg.speed,
        seg.text
    ));
    format!("{:x}", hasher.finalize())
}

pub struct TtsService {
    path: PathBuf,
    cache_dir: PathBuf,
    config: TtsConfig,
}

impl TtsService {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE_NAME);
        let cache_dir = data_dir.join(CACHE_DIR_NAME);
        let mut config = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<TtsConfig>(&s).ok())
            .unwrap_or_default();
        if !config.api_key.is_empty() {
            config.api_key = secret_store::unprotect(&config.api_key);
        }
        config.sanitize();
        Self {
            path,
            cache_dir,
            config,
        }
    }

    pub fn get(&self) -> TtsConfig {
        self.config.clone()
    }

    pub fn get_public(&self) -> TtsConfig {
        self.config.to_public_view()
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    pub fn update(&mut self, incoming: TtsConfig) -> Result<TtsConfig, String> {
        let merged = TtsConfig::merge_from_client(incoming, &self.config);
        let mut disk = merged.clone();
        if !disk.api_key.is_empty() {
            disk.api_key = secret_store::protect(&disk.api_key)?;
        }
        disk.has_api_key = !merged.api_key.trim().is_empty();
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
        }
        let body = serde_json::to_string_pretty(&disk).map_err(|e| format!("序列化失败: {e}"))?;
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, body).map_err(|e| format!("写入临时文件失败: {e}"))?;
        fs::rename(&tmp, &self.path).map_err(|e| format!("保存 TTS 配置失败: {e}"))?;
        self.config = merged.clone();
        Ok(merged.to_public_view())
    }

    pub fn clear_cache(&self) -> usize {
        self.inventory(false)
            .map(|files| remove_entries(files).0)
            .unwrap_or_default()
    }

    fn inventory(&self, expired_only: bool) -> std::io::Result<Vec<CacheEntry>> {
        inventory(&self.cache_dir, &self.config, expired_only)
    }

    pub fn expired_preview(&self) -> std::io::Result<CachePreview> {
        self.inventory(true).map(|files| preview(&files))
    }

    // 只操作本次复核的文件集合，不接受客户端提供的路径或文件名。
    pub fn clear_expired(&self, expected: &str) -> std::io::Result<(usize, u64)> {
        let files = self.inventory(true)?;
        if files.is_empty() || preview(&files).preview != expected {
            return Err(std::io::Error::other("缓存已变化，请刷新后重试"));
        }
        Ok(remove_entries(files))
    }
}

#[derive(Serialize, Default)]
pub struct CachePreview {
    pub count: usize,
    pub bytes: u64,
    pub preview: String,
}

struct CacheEntry {
    path: PathBuf,
    bytes: u64,
    modified: std::time::SystemTime,
}

// 只认合成器生成的十六进制小写文件名与实际音频格式，排除临时文件、软链接、
// 截断文件和用户作为音色样本绑定的文件。兼容播放的其他格式不参与清理。
pub fn is_generated_cache(name: &str) -> bool {
    is_valid_cache_filename(name)
        && !name.ends_with(".ogg")
        && !name.bytes().any(|b| b.is_ascii_uppercase())
}

fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

fn inventory(dir: &Path, cfg: &TtsConfig, expired_only: bool) -> std::io::Result<Vec<CacheEntry>> {
    let info = match dir.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        result => result?,
    };
    if !info.is_dir() || is_link(&info) {
        return Err(std::io::Error::other("缓存目录无效"));
    }
    let now = std::time::SystemTime::now();
    let mut files = Vec::new();
    for item in fs::read_dir(dir)? {
        let entry = item?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !is_generated_cache(name)
            || cfg.character_voices.iter().any(|b| {
                b.ref_audio_path
                    .rsplit(['/', '\\'])
                    .next()
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
        {
            continue;
        }
        let meta = entry.metadata()?;
        if !meta.is_file() || is_link(&meta) || meta.len() < 64 {
            continue;
        }
        let modified = meta.modified()?;
        if expired_only
            && now.duration_since(modified).unwrap_or_default() < Duration::from_secs(7 * 86400)
        {
            continue;
        }
        files.push(CacheEntry {
            path: entry.path(),
            bytes: meta.len(),
            modified,
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

fn preview(files: &[CacheEntry]) -> CachePreview {
    let mut hash = Sha256::new();
    let mut bytes = 0;
    for file in files {
        hash.update(file.path.file_name().unwrap_or_default().as_encoded_bytes());
        hash.update(file.bytes.to_le_bytes());
        hash.update(
            file.modified
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
                .to_le_bytes(),
        );
        bytes += file.bytes;
    }
    CachePreview {
        count: files.len(),
        bytes,
        preview: format!("{:x}", hash.finalize()),
    }
}

fn remove_entries(files: Vec<CacheEntry>) -> (usize, u64) {
    let mut removed = 0;
    let mut bytes = 0;
    for file in files {
        let Some(dir) = file.path.parent() else {
            continue;
        };
        if !dir
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() && !is_link(&m))
        {
            break;
        }
        let Ok(meta) = file.path.symlink_metadata() else {
            continue;
        };
        if meta.is_file()
            && !is_link(&meta)
            && meta.len() == file.bytes
            && meta.modified().ok() == Some(file.modified)
            && fs::remove_file(file.path).is_ok()
        {
            removed += 1;
            bytes += file.bytes;
        }
    }
    (removed, bytes)
}

/// 校验缓存文件名白名单（仅允许 `<64位十六进制>.(mp3|wav|ogg)`，严防目录穿越）。
pub fn is_valid_cache_filename(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(ext, "mp3" | "wav" | "ogg")
        && stem.len() == 64
        && stem.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn mime_for_cache_filename(name: &str) -> &'static str {
    if name.ends_with(".wav") {
        "audio/wav"
    } else if name.ends_with(".ogg") {
        "audio/ogg"
    } else {
        "audio/mpeg"
    }
}

fn prune_cache_if_needed(cache_dir: &Path, cfg: &TtsConfig) {
    let Ok(mut files) = inventory(cache_dir, cfg, false) else {
        return;
    };
    if files.len() > MAX_CACHE_FILES {
        files.sort_by_key(|file| file.modified);
        files.truncate(files.len() - MAX_CACHE_FILES);
        remove_entries(files);
    }
}

/// 合成单个分段并落盘缓存（命中缓存直接秒返）。
pub async fn synthesize_segment_to_cache(
    cache_dir: &Path,
    cfg: &TtsConfig,
    seg: &TtsSegmentPlan,
) -> Result<(String, bool), String> {
    let key = segment_cache_key(cfg, seg);
    let ext = match cfg.provider {
        TtsProviderKind::GptSovits | TtsProviderKind::Indextts2 => "wav",
        TtsProviderKind::OpenaiCompat | TtsProviderKind::BrowserTts => "mp3",
    };
    let filename = format!("{key}.{ext}");
    let target = cache_dir.join(&filename);
    if cache_dir
        .symlink_metadata()
        .is_ok_and(|m| !m.is_dir() || is_link(&m))
    {
        return Err("缓存目录无效".into());
    }
    if target
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && !is_link(&m))
    {
        return Ok((filename, true));
    }

    let base = cfg.base_url.trim().trim_end_matches('/');
    if base.is_empty() {
        return Err("TTS 接口地址 Base URL 不能为空".to_string());
    }

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(90))
        .user_agent("Kedai/0.4.5")
        .build()
        .map_err(|e| format!("初始化 HTTP 客户端失败: {e}"))?;

    let resp = match cfg.provider {
        TtsProviderKind::OpenaiCompat => {
            let url = if base.ends_with("/audio/speech") {
                base.to_string()
            } else {
                format!("{base}/audio/speech")
            };
            let mut req = client.post(url).json(&json!({
                "model": if cfg.model.is_empty() { "tts-1" } else { cfg.model.as_str() },
                "input": seg.text,
                "voice": seg.voice,
                "response_format": "mp3",
                "speed": seg.speed,
            }));
            if !cfg.api_key.trim().is_empty() {
                req = req.bearer_auth(cfg.api_key.trim());
            }
            req.send()
                .await
                .map_err(|e| format!("请求 OpenAI 兼容 TTS 失败: {e}"))?
        }
        TtsProviderKind::GptSovits => {
            let url = if base.ends_with("/tts") {
                base.to_string()
            } else {
                format!("{base}/tts")
            };
            let mut body = json!({
                "text": seg.text,
                "text_lang": cfg.text_lang,
                "prompt_lang": cfg.text_lang,
                "speed_factor": seg.speed,
                "media_type": "wav",
            });
            if !seg.ref_audio_path.is_empty() {
                body["ref_audio_path"] = json!(seg.ref_audio_path);
            }
            if !seg.prompt_text.is_empty() {
                body["prompt_text"] = json!(seg.prompt_text);
            }
            let mut req = client.post(url).json(&body);
            if !cfg.api_key.trim().is_empty() {
                req = req.bearer_auth(cfg.api_key.trim());
            }
            req.send()
                .await
                .map_err(|e| format!("请求 GPT-SoVITS 失败: {e}"))?
        }
        TtsProviderKind::Indextts2 => {
            let url = if base.ends_with("/tts") {
                base.to_string()
            } else {
                format!("{base}/tts")
            };
            let mut body = json!({
                "text": seg.text,
                "speed": seg.speed,
            });
            if !seg.ref_audio_path.is_empty() {
                body["spk_audio_prompt"] = json!(seg.ref_audio_path);
            } else if !seg.voice.is_empty() {
                body["voice"] = json!(seg.voice);
            }
            let mut req = client.post(url).json(&body);
            if !cfg.api_key.trim().is_empty() {
                req = req.bearer_auth(cfg.api_key.trim());
            }
            req.send()
                .await
                .map_err(|e| format!("请求 IndexTTS2 失败: {e}"))?
        }
        TtsProviderKind::BrowserTts => {
            return Err("系统语音模式在客户端直接朗读，无需服务端合成".to_string());
        }
    };

    let status = resp.status();
    if !status.is_success() {
        let err_body = resp.text().await.unwrap_or_default();
        let brief: String = err_body.chars().take(180).collect();
        return Err(format!("TTS 接口返回 HTTP {}: {}", status.as_u16(), brief));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("读取音频响应失败: {e}"))?;
    if bytes.len() < 64 {
        return Err("TTS 返回的音频数据为空或损坏".to_string());
    }

    fs::create_dir_all(cache_dir).map_err(|e| format!("创建音频缓存目录失败: {e}"))?;
    let tmp = target.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&tmp, &bytes).map_err(|e| format!("写入音频缓存失败: {e}"))?;
    fs::rename(&tmp, &target).map_err(|e| format!("提交音频缓存失败: {e}"))?;
    prune_cache_if_needed(cache_dir, cfg);

    Ok((filename, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_thinking_and_segments_dialogue_with_character_voices() {
        let mut cfg = TtsConfig {
            narrator_voice: "narrator-zh".into(),
            default_dialogue_voice: "girl-default".into(),
            ..TtsConfig::default()
        };
        cfg.character_voices.push(TtsVoiceBinding {
            id: "v1".into(),
            character_name: "矢车菊".into(),
            voice: "cornflower-soft".into(),
            ref_audio_path: String::new(),
            prompt_text: String::new(),
            speed: 0.95,
        });

        let raw = "<think>内部思考不应被念出来</think>\n她轻轻拉住衣袖，矢车菊低声说：“千夏姐姐，今天好暖和。”\n窗外起风了。\n[image: anime girl]";
        let segs = segment_for_tts(&cfg, raw, Some("矢车菊"), None, None);
        assert_eq!(segs.len(), 3);
        assert!(!segs[0].is_dialogue);
        assert_eq!(segs[0].voice, "narrator-zh");
        assert!(!segs[0].text.contains("内部思考"));
        assert!(segs[1].is_dialogue);
        assert_eq!(segs[1].speaker, "矢车菊");
        assert_eq!(segs[1].voice, "cornflower-soft");
        assert_eq!(segs[1].text, "千夏姐姐，今天好暖和。");
        assert!(!segs[2].is_dialogue);
        assert!(!segs[2].text.contains("image"));
    }

    #[test]
    fn masks_api_key_and_validates_cache_filenames() {
        let cfg = TtsConfig {
            api_key: "sk-secret-key".into(),
            ..TtsConfig::default()
        };
        let pub_view = cfg.to_public_view();
        assert!(pub_view.has_api_key);
        assert_eq!(pub_view.api_key, API_KEY_MASK);

        let seg = TtsSegmentPlan {
            index: 0,
            text: "你好".into(),
            speaker: "旁白".into(),
            is_dialogue: false,
            voice: "alloy".into(),
            ref_audio_path: String::new(),
            prompt_text: String::new(),
            speed: 1.0,
        };
        let key = segment_cache_key(&cfg, &seg);
        assert!(is_valid_cache_filename(&format!("{key}.mp3")));
        assert!(!is_valid_cache_filename("../secret.mp3"));
        assert!(!is_valid_cache_filename("abc.exe"));
    }

    #[test]
    fn cleanup_and_eviction_leave_unmanaged_files_alone() {
        let d = crate::utils::test_support::TempDataDir::new("tts-eviction");
        let svc = TtsService::load(d.path());
        let path = svc.cache_dir();
        fs::create_dir_all(path).unwrap();
        for file in ["note.txt", "recording.mp3", "sample.wav", "in-flight.tmp"] {
            fs::write(path.join(file), b"keep").unwrap();
        }
        for i in 0..=MAX_CACHE_FILES {
            fs::write(path.join(format!("{i:064x}.mp3")), [1; 80]).unwrap();
        }
        prune_cache_if_needed(path, &svc.config);
        let removed = svc.clear_cache();
        assert_eq!(removed, MAX_CACHE_FILES);
        assert_eq!(fs::read_dir(path).unwrap().count(), 4);
    }

    #[cfg(unix)]
    #[test]
    fn cleanup_refuses_linked_cache_directory() {
        let d = crate::utils::test_support::TempDataDir::new("tts-linked-cache");
        let svc = TtsService::load(d.path());
        let target = d.join("personal");
        fs::create_dir_all(&target).unwrap();
        let keep = target.join(format!("{:064x}.mp3", 1));
        fs::write(&keep, [3; 80]).unwrap();
        std::os::unix::fs::symlink(&target, svc.cache_dir()).unwrap();
        assert_eq!(svc.clear_cache(), 0);
        assert!(keep.exists());
    }
}
