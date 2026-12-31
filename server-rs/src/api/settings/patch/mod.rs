// 各设置域只操作候选快照，调用方负责全量验证通过后再保存。
use crate::services::settings_service::RuntimeSettings;

use super::UpdateSettingsBody;

mod agent;
mod bundles;
mod connection;
mod generation;
mod memory;
mod tools;

#[cfg(test)]
mod tests;

/// 字段级校验失败:带字段名(给测试/日志定位)与用户可读文案(直接回 400)。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PatchError {
    pub(crate) field: &'static str,
    pub(crate) message: String,
}

impl PatchError {
    pub(crate) fn new(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            field,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for PatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// 补丁的副作用回执:连接数组路径显式清空密钥时收集的 profile id,
/// 交给 `save_with_cleared_connection_keys` 绕开磁盘密文保真兜底。
#[derive(Debug, Default)]
pub(crate) struct PatchOutcome {
    pub(crate) cleared_key_ids: Vec<String>,
}

/// 按固定域顺序应用整批 patch。任一字段非法即返回 `Err`,调用方丢弃 candidate
/// (不落盘、不替换内存),因此「整批原子」由调用方的事务边界保证。
pub(crate) fn apply(
    s: &mut RuntimeSettings,
    body: &UpdateSettingsBody,
) -> Result<PatchOutcome, PatchError> {
    let cleared_key_ids = connection::apply(s, body)?;
    generation::apply(s, body)?;
    agent::apply(s, body)?;
    tools::apply(s, body)?;
    memory::apply(s, body)?;
    bundles::apply(s, body)?;
    Ok(PatchOutcome { cleared_key_ids })
}
