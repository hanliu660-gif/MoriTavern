//! 全局默认副 API（辅助轻快模型）配置：落盘至 `DATA_DIR/aux_api.json`（仅本机生效，不跨端覆写密钥）。
//!
//! 当结构化记忆表、会话压缩摘要、剧情联动小手机、生图提词副 API 等模块的独立连接留空时，
//! 自动继承这里的全局副 API（仍未配置则回退当前主聊天连接）。

use crate::utils::fs_atomic::write_atomic;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const AUX_API_FILE: &str = "aux_api.json";

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuxApiConfig {
    /// 全局副 API 使用的连接 ID（来自 settings.connections；留空表示未设置，各模块回退主连接）
    #[serde(default)]
    pub connection_id: String,
    /// 可选：覆写该连接的默认模型（如指定 Flash / Mini 等快模型）
    #[serde(default)]
    pub model_override: String,
    /// 后台任务（会话压缩 / 记忆表 / 小手机）是否自动套用 ST 预设破限框架与 prompt_only 正则（默认开启）
    #[serde(default = "default_true")]
    pub apply_preset_framing: bool,
    /// 可选：后台任务专用预设 ID（"" = 跟随当前激活 ST 预设，"__none__" = 不套用，其余 = 指定预设库 ID）
    #[serde(default)]
    pub preset_id: String,
}

impl Default for AuxApiConfig {
    fn default() -> Self {
        Self {
            connection_id: String::new(),
            model_override: String::new(),
            apply_preset_framing: true,
            preset_id: String::new(),
        }
    }
}

impl AuxApiConfig {
    pub fn sanitized(mut self) -> Self {
        self.connection_id = self.connection_id.trim().to_string();
        self.model_override = self.model_override.trim().to_string();
        self.preset_id = self.preset_id.trim().to_string();
        if self.preset_id == "__none__" {
            self.apply_preset_framing = false;
        }
        self
    }

    pub fn load(data_dir: &Path) -> Self {
        Self::try_load(data_dir).unwrap_or_default()
    }

    fn try_load(data_dir: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(data_dir.join(AUX_API_FILE)) {
            Ok(raw) => serde_json::from_str::<Self>(&raw)
                .map(Self::sanitized)
                .map_err(|_| "全局副 API 配置损坏，请重新保存配置".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err("无法读取全局副 API 配置，请检查文件权限".into()),
        }
    }

    pub fn save(&self, data_dir: &Path) -> Result<(), String> {
        let clean = self.clone().sanitized();
        let text = serde_json::to_string_pretty(&clean).map_err(|e| e.to_string())?;
        write_atomic(&data_dir.join(AUX_API_FILE), text.as_bytes()).map_err(|e| e.to_string())
    }
}

/// 按「模块显式配置 > 全局默认副 API > 回退主连接（双空）」三级优先级解析 `(connection_id, model_override)`。
pub fn effective_aux_target(
    data_dir: &Path,
    explicit_connection_id: &str,
    explicit_model_override: &str,
) -> (String, String) {
    checked_aux_target(data_dir, explicit_connection_id, explicit_model_override)
        .unwrap_or_default()
}

/// 压缩时不能把无法读取的配置解释为允许改投主连接。
pub(crate) fn checked_aux_target(
    data_dir: &Path,
    explicit_connection_id: &str,
    explicit_model_override: &str,
) -> Result<(String, String), String> {
    let ec = explicit_connection_id.trim();
    let em = explicit_model_override.trim();
    if !ec.is_empty() || !em.is_empty() {
        return Ok((ec.to_string(), em.to_string()));
    }
    let global = AuxApiConfig::try_load(data_dir)?;
    Ok((global.connection_id, global.model_override))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_explicit_over_global_and_persists() {
        let dir = std::env::temp_dir().join(format!("kedai-aux-api-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // 未配置时均为空（回退主连接）
        assert_eq!(
            effective_aux_target(&dir, "", ""),
            (String::new(), String::new())
        );

        // 保存全局副 API 后，模块留空自动继承
        AuxApiConfig {
            connection_id: " conn-fast ".into(),
            model_override: " gemini-2.5-flash ".into(),
            apply_preset_framing: true,
            preset_id: String::new(),
        }
        .save(&dir)
        .unwrap();
        assert_eq!(
            effective_aux_target(&dir, "", ""),
            ("conn-fast".into(), "gemini-2.5-flash".into())
        );

        // 模块显式覆盖时优先使用模块自身配置
        assert_eq!(
            effective_aux_target(&dir, "conn-special", "gpt-4o-mini"),
            ("conn-special".into(), "gpt-4o-mini".into())
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
