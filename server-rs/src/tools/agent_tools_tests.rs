use super::*;
#[tokio::test]
async fn test_role_tool() {
    let reg = ToolRegistry::new();
    register_role(&reg);
    let out = reg
        .execute(
            "role",
            r#"{"sides":6,"count":4}"#,
            ToolContext {
                session_id: "s".into(),
                character_id: "c".into(),
            },
        )
        .await
        .unwrap();
    let v: Value = serde_json::from_str(&out).unwrap();
    let rolls = v["rolls"].as_array().unwrap();
    assert_eq!(rolls.len(), 4);
    for r in rolls {
        let n = r.as_i64().unwrap();
        assert!((1..=6).contains(&n));
    }
    let total: i64 = rolls.iter().map(|r| r.as_i64().unwrap()).sum();
    assert_eq!(v["total"].as_i64().unwrap(), total);
    // 范围模式
    let out2 = reg
        .execute(
            "role",
            r#"{"min":10,"max":20,"count":2}"#,
            ToolContext {
                session_id: "s".into(),
                character_id: "c".into(),
            },
        )
        .await
        .unwrap();
    let v2: Value = serde_json::from_str(&out2).unwrap();
    for r in v2["rolls"].as_array().unwrap() {
        assert!((10..=20).contains(&r.as_i64().unwrap()));
    }
}
