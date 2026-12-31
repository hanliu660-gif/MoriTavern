// 写作文风与长程一致性参数。
use crate::services::settings_service::{
    is_valid_literary_recommend_preset, is_valid_literary_style_preset, literary_recommend_values,
    LiteraryRecommendSnapshot, RuntimeSettings,
};

use super::super::UpdateSettingsBody;
use super::PatchError;

pub(super) fn apply(s: &mut RuntimeSettings, body: &UpdateSettingsBody) -> Result<(), PatchError> {
    if let Some(v) = body.literary_bundle_enabled {
        s.literary_bundle_enabled = v;
    }
    // 文学包文风预设(LIT-6):空 = 不注入;未知取值 400(不静默回退)。
    // 角色扮演侧纯扁平字段(同上方开关的直写口径)。
    if let Some(v) = &body.literary_style_preset {
        let t = v.trim().to_string();
        if !is_valid_literary_style_preset(&t) {
            return Err(PatchError::new(
                "literary_style_preset",
                "literary_style_preset 仅支持 plain / classical / lightnovel / hardboiled(空 = 不注入)",
            ));
        }
        s.literary_style_preset = t;
    }
    // 文学包长程一致性推荐档(LIT-7):**显式选档才写入既有三项数值**,可回退。
    //  - 首次选档:先拍「写入前原值」快照再写档值;档间切换**不重拍**(快照始终是采纳前);
    //  - 选回空串:有快照按快照恢复(**写入前原值,不是默认值**),无快照则不动;
    //  - 未知取值 400;越界仍由 secret.rs 的既有钳制兜底(不新增校验口径)。
    // 位置:本域在 generation 之后——同一请求里两者同时出现时以「选档」为准
    // (选档是更明确的用户意图);前端同一分区不会同时发两者。
    if let Some(v) = &body.literary_recommend_preset {
        let t = v.trim().to_string();
        if !is_valid_literary_recommend_preset(&t) {
            return Err(PatchError::new(
                "literary_recommend_preset",
                "literary_recommend_preset 仅支持 medium / long(空 = 不改变)",
            ));
        }
        if t.is_empty() {
            if let Some(snap) = s.literary_recommend_snapshot.take() {
                s.compaction_mode = snap.compaction_mode;
                s.compaction_threshold = snap.compaction_threshold;
                s.compaction_keep_recent = snap.compaction_keep_recent;
            }
        } else if let Some(values) = literary_recommend_values(&t) {
            if s.literary_recommend_snapshot.is_none() {
                s.literary_recommend_snapshot = Some(LiteraryRecommendSnapshot {
                    compaction_mode: s.compaction_mode.clone(),
                    compaction_threshold: s.compaction_threshold,
                    compaction_keep_recent: s.compaction_keep_recent,
                });
            }
            s.compaction_mode = values.compaction_mode.to_string();
            s.compaction_threshold = values.compaction_threshold;
            s.compaction_keep_recent = values.compaction_keep_recent;
        }
        s.literary_recommend_preset = t;
    }
    // 修改其他设置不能重写用户的提示词，含逐字匹配旧内置模板的情况。
    Ok(())
}
