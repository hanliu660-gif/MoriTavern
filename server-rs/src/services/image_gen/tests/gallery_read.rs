use super::{sample_png_bytes, temp_service};
use crate::services::image_gen::gallery::GalleryEntry;
use serde_json::{json, Value};

fn item(id: &str, rating: Option<&str>) -> Value {
    json!({
        "id": id, "mime": "image/png", "width": 8, "height": 8, "aspect": "1:1",
        "prompt": "灯塔", "provider": "fixture", "model": "fixture", "seed": 1,
        "rating": rating, "elapsed_ms": 2, "created_at": "2001-01-01T00:00:00Z"
    })
}

fn ids(rows: &[GalleryEntry]) -> Vec<&str> {
    rows.iter().map(|row| row.item.id.as_str()).collect()
}

#[test]
fn gallery_uses_only_image_metadata_and_stops_after_the_requested_rows() -> Result<(), String> {
    let (_dir, svc, sessions, cid) = temp_service();
    let session = sessions.create(&cid, None)?;
    let old = sessions.add_message(&session.id, "assistant", "早期记录", json!({}))?;
    let fresh = sessions.add_message(
        &session.id,
        "assistant",
        "较新的记录",
        json!({"generated_images": [{"slot_id":"new","items":[item("new.png", None)]}]}),
    )?;
    // 仅在临时数据库内构造视图。读取正文或更早行的 extra 时 SQLite 会报告整数溢出。
    // 列表只要第一张图，不能先读完整个会话或先加载聊天正文。
    {
        let conn = sessions.db().write();
        conn.execute_batch(&format!(
            "ALTER TABLE messages RENAME TO gallery_source;
             CREATE VIEW messages AS
             SELECT id, session_id, role, abs(-9223372036854775808) AS content,
                    CASE WHEN id = {} THEN abs(-9223372036854775808) ELSE extra END AS extra,
                    created_at
             FROM gallery_source;",
            old.id
        ))
        .map_err(|e| e.to_string())?;
        assert!(conn
            .query_row(
                "SELECT content FROM messages WHERE id=?1",
                [fresh.id],
                |_| Ok(())
            )
            .is_err());
        assert!(conn
            .query_row("SELECT extra FROM messages WHERE id=?1", [old.id], |_| Ok(
                ()
            ))
            .is_err());
    }
    let rows = svc.list_gallery(Some(&session.id), None, None, 1);
    assert_eq!(ids(&rows), ["new.png"]);
    assert_eq!(rows[0].message_id, fresh.id);
    Ok(())
}

#[test]
fn gallery_preserves_swipes_versions_and_filters_without_reading_files() -> Result<(), String> {
    let (_dir, svc, sessions, cid) = temp_service();
    let empty = sessions.create(&cid, Some("空会话"))?;
    let session = sessions.create(&cid, Some("重绘版本"))?;
    let old = sessions.add_message(
        &session.id,
        "assistant",
        "旧消息",
        json!({"generated_images":[{"slot_id":"older",
            "items":[item("same.png", Some("nsfw")), item("older.png", None)]}]}),
    )?;
    let latest = sessions.add_message(
        &session.id,
        "assistant",
        "带有多张图片的消息",
        json!({"unrelated":true,"generated_images":[
            {"slot_id":"first","swipe_index":3,"active_index":1,
                "items":[item("a.png", None),item("b.png", Some("nsfw")),item("c.png", None)]},
            {"slot_id":"second","active_index":9,
                "items":[item("same.png", None),item("b.png", None),item("d.png", Some("nsfw"))]}
        ]}),
    )?;
    sessions.add_message(&session.id, "user", "无绘图数据", json!({}))?;
    sessions.add_message(
        &session.id,
        "assistant",
        "缺字段",
        json!({
            "generated_images":[{"slot_id":"wrong","items":[{}]}]
        }),
    )?;
    let png = sample_png_bytes(8, 8);
    let standalone = svc.images.save_generated("image/png", &png)?;
    let private = svc.images.save("reference", "image/png", &png)?;
    let filtered = |rating, limit| svc.list_gallery(Some(&session.id), None, rating, limit);

    // 保留缺失本地文件的消息记录，按消息 ID 倒序，先当前版本再逆序列出同槽其它版本。
    let rows = filtered(None, 20);
    assert_eq!(
        ids(&rows),
        ["b.png", "c.png", "a.png", "d.png", "same.png", "older.png"]
    );
    assert_eq!(rows[0].message_id, latest.id);
    assert_eq!(rows[0].slot_id, "first");
    assert_eq!(rows[0].swipe_index, 3);
    assert_eq!(rows[5].message_id, old.id);
    assert_eq!(ids(&filtered(None, 0)), ["b.png"]);
    assert_eq!(ids(&filtered(Some("all"), 2)), ["b.png", "c.png"]);
    // 仍先按文件 ID 去重再按评级筛选，较早的同名作品不能改变最新评级。
    assert_eq!(ids(&filtered(Some("nsfw"), 10)), ["b.png", "d.png"]);
    assert_eq!(
        ids(&filtered(Some("sfw"), 10)),
        ["c.png", "a.png", "same.png", "older.png"]
    );
    assert!(svc.list_gallery(Some(&empty.id), None, None, 20).is_empty());
    assert!(svc.list_gallery(None, Some("missing"), None, 20).is_empty());
    let by_character = svc.list_gallery(None, Some(&cid), None, 20);
    assert_eq!(ids(&by_character), ids(&rows));
    let all = svc.list_gallery(None, None, None, 20);
    assert_eq!(all[0].item.id, standalone.id);
    assert_eq!(ids(&all[1..]), ids(&rows));
    assert!(!all.iter().any(|entry| entry.item.id == private.id));
    Ok(())
}
