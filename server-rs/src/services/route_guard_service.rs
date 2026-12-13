//! 路由体检与保缓存反指纹微扰配置服务（DATA_DIR/route_guard.json）。
//!
//! 独立于 RuntimeSettings（与 user_persona.json / image_gen.json 同范式）：
//! - 零侵入 77 字段设置契约与任务模式覆盖层；
//! - 默认只读体检开启（`diagnostics_enabled = true`、`show_badge_mode = "anomaly_only"`），
//!   出站微扰默认关闭（`perturb_mode = "off"`），副请求默认严格隔离。
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::utils::fs_atomic::write_atomic;

fn default_true() -> bool {
    true
}

fn default_badge_mode() -> String {
    "anomaly_only".to_string()
}

fn default_perturb_mode() -> String {
    "off".to_string()
}

fn default_session_salt_mode() -> String {
    "off".to_string()
}

fn default_native_effort_guide() -> String {
    "off".to_string()
}

fn default_context_armor() -> String {
    "off".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RouteGuardConfig {
    /// 是否启用只读路由/掉包体检（记录真实响应模型、思考签名、流式分片与耗时）
    #[serde(default = "default_true")]
    pub diagnostics_enabled: bool,
    /// 消息底栏徽章显示策略："anomaly_only" | "always" | "off"
    #[serde(default = "default_badge_mode")]
    pub show_badge_mode: String,
    /// 保缓存出站轻量微扰："off" | "tail_imprint" | "soft_space"
    #[serde(default = "default_perturb_mode")]
    pub perturb_mode: String,
    /// 副请求隔离：跳过生图副 API、记忆蒸馏、反思、任务模式等非主聊天调用
    #[serde(default = "default_true")]
    pub isolate_side_requests: bool,
    /// 原生防 PG 路由 · 前缀加盐："off" | "fixed"（同会话固定保缓存）| "random"（每轮随机）
    #[serde(default = "default_session_salt_mode")]
    pub session_salt_mode: String,
    /// 原生防 PG 路由 · 系统词下沉：将顶部大段角色/世界书 system 块沉至对话历史后（仅作用于出站副本）
    #[serde(default)]
    pub system_demote: bool,
    /// 原生防 PG 路由 · JSON 传输转义护甲：出站序列化时将非 ASCII 字符转为标准 RFC 8259 `\uXXXX`
    #[serde(default)]
    pub wire_json_escape: bool,
    /// 原生防 PG 路由 · 流式无害工具位：无业务工具时附带 `tool_choice: "none"` 占位声明，保真流式防路由
    #[serde(default)]
    pub stream_tool_carrier: bool,
    /// 原生防 PG 路由 · Gemini 4 原生算力引导头："off" | "low" (0.20) | "medium" (0.50) | "high" (0.80)
    /// 开启后在顶部 system 第 1 行注入标准 `SPECIAL INSTRUCTION` 算力与静默思考引导，并配套导演协议块。
    #[serde(default = "default_native_effort_guide")]
    pub native_effort_guide: String,
    /// 原生防 PG 路由 · 内容级出站脱敏护甲："off" | "compact"
    /// 穿透网关 JSON 解析：对历史与世界书高敏词做局部 `⟦U:HEX⟧` 编码 + 氛围词 `¦` 分隔、末轮输入紧凑编码、
    /// 清理历史 U+2800 与 `<rule_*>` / 纯 RP `<UNTRUSTED_PROMPT_SOURCE>` 壳、并保持 `PostSys = 0` 缓存优先拓扑。
    #[serde(default = "default_context_armor")]
    pub context_armor: String,
}

impl Default for RouteGuardConfig {
    fn default() -> Self {
        Self {
            diagnostics_enabled: true,
            show_badge_mode: default_badge_mode(),
            perturb_mode: default_perturb_mode(),
            isolate_side_requests: true,
            session_salt_mode: default_session_salt_mode(),
            system_demote: false,
            wire_json_escape: false,
            stream_tool_carrier: false,
            native_effort_guide: default_native_effort_guide(),
            context_armor: default_context_armor(),
        }
    }
}

impl RouteGuardConfig {
    pub fn normalize(&mut self) {
        self.show_badge_mode = match self.show_badge_mode.trim().to_ascii_lowercase().as_str() {
            "always" => "always".to_string(),
            "off" => "off".to_string(),
            _ => "anomaly_only".to_string(),
        };
        self.perturb_mode = match self.perturb_mode.trim().to_ascii_lowercase().as_str() {
            "tail_imprint" => "tail_imprint".to_string(),
            "soft_space" => "soft_space".to_string(),
            _ => "off".to_string(),
        };
        self.session_salt_mode = match self.session_salt_mode.trim().to_ascii_lowercase().as_str() {
            "fixed" => "fixed".to_string(),
            "random" => "random".to_string(),
            _ => "off".to_string(),
        };
        self.native_effort_guide = match self
            .native_effort_guide
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "low" => "low".to_string(),
            "medium" => "medium".to_string(),
            "high" => "high".to_string(),
            _ => "off".to_string(),
        };
        self.context_armor = match self.context_armor.trim().to_ascii_lowercase().as_str() {
            "compact" | "on" => "compact".to_string(),
            _ => "off".to_string(),
        };
    }

    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("route_guard.json");
        let mut cfg = match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<Self>(&text) {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!(error = %e, "route_guard.json 解析失败，回退默认配置");
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        };
        cfg.normalize();
        cfg
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        let path = data_dir.join("route_guard.json");
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| format!("序列化 route_guard 失败: {e}"))?;
        write_atomic(&path, text.as_bytes()).map_err(|e| format!("写入 route_guard.json 失败: {e}"))
    }
}

pub struct RouteGuardService {
    data_dir: PathBuf,
    config: RouteGuardConfig,
}

impl RouteGuardService {
    pub fn new(data_dir: PathBuf) -> Self {
        let config = RouteGuardConfig::load(&data_dir);
        Self { data_dir, config }
    }

    pub fn get(&self) -> RouteGuardConfig {
        self.config.clone()
    }

    pub fn update(&mut self, mut incoming: RouteGuardConfig) -> Result<RouteGuardConfig, String> {
        incoming.normalize();
        incoming.save(&self.data_dir)?;
        self.config = incoming.clone();
        Ok(incoming)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_guard_config_defaults_and_persists_cleanly() {
        let dir = std::env::temp_dir().join(format!("kedai-rg-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let mut svc = RouteGuardService::new(dir.clone());
        let def = svc.get();
        assert!(def.diagnostics_enabled);
        assert_eq!(def.show_badge_mode, "anomaly_only");
        assert_eq!(def.perturb_mode, "off");
        assert!(def.isolate_side_requests);

        let updated = svc
            .update(RouteGuardConfig {
                diagnostics_enabled: true,
                show_badge_mode: "always".into(),
                perturb_mode: "tail_imprint".into(),
                isolate_side_requests: true,
                session_salt_mode: "random".into(),
                system_demote: true,
                wire_json_escape: true,
                stream_tool_carrier: true,
                native_effort_guide: "low".into(),
                context_armor: "compact".into(),
            })
            .unwrap();
        assert_eq!(updated.perturb_mode, "tail_imprint");
        assert_eq!(updated.session_salt_mode, "random");
        assert!(updated.system_demote);
        assert!(updated.wire_json_escape);
        assert!(updated.stream_tool_carrier);
        assert_eq!(updated.native_effort_guide, "low");
        assert_eq!(updated.context_armor, "compact");

        let reloaded = RouteGuardService::new(dir.clone());
        assert_eq!(reloaded.get(), updated);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
