use super::{
    current_swipe_index, message_digest, now_iso, GeneratedImageItem, GeneratedImageSlot,
    ImageGenService, MessageTarget,
};
use crate::models::types::MessageRecord;
use rusqlite::{params, TransactionBehavior};
use serde_json::Value;

const STALE: &str = "原消息或分支已变化";
const FAILED: &str = "未能写入原消息";

/// 已经切换分支时，在首次模型调用和出图前均不再使用旧插画槽。
pub(crate) fn validate_branch(
    msg: &MessageRecord,
    index: Option<usize>,
    slot: Option<&str>,
) -> Result<(), String> {
    let current = current_swipe_index(&msg.extra);
    if index.is_some_and(|i| i != current) {
        return Err(STALE.into());
    }
    if let Some(value) = msg.extra.get("generated_images").filter(|v| !v.is_null()) {
        let slots: Vec<GeneratedImageSlot> = serde_json::from_value(value.clone())
            .map_err(|_| "无法核对现有插画，未提交本次请求。")?;
        if slots
            .iter()
            .any(|s| Some(s.slot_id.as_str()) == slot && s.swipe_index != current)
        {
            return Err(STALE.into());
        }
    }
    Ok(())
}

impl ImageGenService {
    fn saved_but_unattached(&self, item: &GeneratedImageItem, reason: String) -> String {
        let Some(path) = self.images.file_path(&item.id).filter(|p| p.is_file()) else {
            return format!("图片已生成，{reason}，未找到本地图片，请核对服务商记录和费用。");
        };
        let id = format!("mori-art-{}", item.id);
        if self
            .images
            .file_path(&id)
            .is_some_and(|new| !new.exists() && std::fs::rename(&path, new).is_ok())
        {
            return format!(
                "图片已保存，{reason}，未附加。请到画廊「全部作品」查看 {id}，并核对费用。"
            );
        }
        if path.is_file() {
            format!(
                "图片已保存，{reason}，未附加。请到画廊「本地历史图片」查看 {}，并核对费用。",
                item.id
            )
        } else {
            format!("图片已生成，{reason}，未找到本地图片，请核对服务商记录和费用。")
        }
    }

    // 模型返回前不能占用数据库。返回后在同一写事务内校验消息、合并最新 extra、刷新会话时间。
    pub(super) fn edit_image_slots(
        &self,
        session_id: &str,
        message_id: i64,
        edit: impl FnOnce(&MessageRecord, &mut Vec<GeneratedImageSlot>) -> Result<(), String>,
    ) -> Result<Vec<GeneratedImageSlot>, String> {
        let mut conn = self.sessions.db().write();
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| FAILED)?;
        let (role, content, raw, created_at): (String, String, String, String) = tx
            .query_row(
                "SELECT role,content,extra,created_at FROM messages WHERE id=?1 AND session_id=?2",
                params![message_id, session_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(|e| {
                if matches!(e, rusqlite::Error::QueryReturnedNoRows) {
                    STALE
                } else {
                    FAILED
                }
            })?;
        let mut msg = MessageRecord {
            id: message_id,
            session_id: session_id.into(),
            role,
            content,
            extra: serde_json::from_str(&raw).map_err(|_| FAILED)?,
            created_at,
        };
        let mut slots = match msg.extra.get("generated_images") {
            None | Some(Value::Null) => Vec::new(),
            Some(value) => serde_json::from_value(value.clone()).map_err(|_| FAILED)?,
        };
        edit(&msg, &mut slots)?;
        msg.extra.as_object_mut().ok_or(FAILED)?.insert(
            "generated_images".into(),
            serde_json::to_value(&slots).map_err(|_| FAILED)?,
        );
        let updated = serde_json::to_string(&msg.extra).map_err(|_| FAILED)?;
        let count = tx.execute(
            "UPDATE messages SET extra=?1 WHERE id=?2 AND session_id=?3 AND created_at=?4 AND content=?5 AND extra=?6",
            params![updated,message_id,session_id,msg.created_at,msg.content,raw],
        ).map_err(|_|FAILED)?;
        if count != 1 {
            return Err(STALE.into());
        }
        if tx
            .execute(
                "UPDATE sessions SET updated_at=?1 WHERE id=?2",
                params![now_iso(), session_id],
            )
            .map_err(|_| FAILED)?
            != 1
        {
            return Err(FAILED.into());
        }
        tx.commit().map_err(|_| FAILED)?;
        Ok(slots)
    }

    pub(super) fn append_item_to_message(
        &self,
        target: &MessageTarget,
        item: &GeneratedImageItem,
    ) -> Result<Vec<GeneratedImageSlot>, String> {
        self.edit_image_slots(&target.session_id, target.message_id, |msg, slots| {
            if message_digest(msg) != target.content_digest
                || msg.created_at != target.created_at
                || current_swipe_index(&msg.extra) != target.swipe_index
            {
                return Err(STALE.into());
            }
            if let Some(slot) = slots.iter_mut().find(|s| s.slot_id == target.slot_id) {
                if slot.swipe_index != target.swipe_index {
                    return Err(STALE.into());
                }
                slot.items.push(item.clone());
                slot.active_index = slot.items.len() - 1;
            } else {
                slots.push(GeneratedImageSlot {
                    slot_id: target.slot_id.clone(),
                    swipe_index: target.swipe_index,
                    anchor_text: target.anchor_text.clone(),
                    position: target.position.clone(),
                    active_index: 0,
                    items: vec![item.clone()],
                });
            }
            Ok(())
        })
        .map_err(|reason| self.saved_but_unattached(item, reason))
    }
}
