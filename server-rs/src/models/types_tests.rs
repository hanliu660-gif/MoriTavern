// 核心类型的 serde 快照 / 线格式冻结用例（自 `types.rs` 整体搬出，2026-11-06）。
//
// 搬出理由：`types.rs` 已接近 file-size ratchet 基线（2509 行），而三档授权新增的
// 字段让它继续增长。测试与类型定义没有耦合关系，整段搬运零语义变化。
//
// 首行 `#![cfg(test)]` 是 check-arch 的「生产区切分」标记，勿移。
#![cfg(test)]

#[cfg(test)]
mod tests {
    use crate::models::types::*;

    /// serde 快照:聊天终态 Finish 事件携带 finish_reason(可观测性问题①,2026-09-15)。
    /// Some 时字段出现,None 时省略——旧客户端忽略未知字段即可,线格式向后兼容。
    /// 锁定聊天路径不再丢弃截断信息(此前 SseEvent::Finish 只有 usage/content)。
    #[test]
    fn sse_finish_event_carries_finish_reason_wire_format() {
        let truncated = SseEvent::Finish {
            usage: TokenUsage::default(),
            content: "半截回复".into(),
            finish_reason: Some("length".into()),
        };
        let v = serde_json::to_value(&truncated).unwrap();
        assert_eq!(v["type"], serde_json::json!("finish"));
        assert_eq!(v["finish_reason"], serde_json::json!("length"));

        let normal = SseEvent::Finish {
            usage: TokenUsage::default(),
            content: "完整回复".into(),
            finish_reason: Some("stop".into()),
        };
        let v = serde_json::to_value(&normal).unwrap();
        assert_eq!(v["finish_reason"], serde_json::json!("stop"));

        // 未下发 finish_reason 时字段省略(不污染线格式,旧客户端兼容)
        let unknown = SseEvent::Finish {
            usage: TokenUsage::default(),
            content: "x".into(),
            finish_reason: None,
        };
        let v = serde_json::to_value(&unknown).unwrap();
        assert!(v.get("finish_reason").is_none(), "None 应省略字段: {v}");
    }

    /// `PlanStep.connection_id` / `max_tool_rounds`(二维批次 5b)的三条线格式护栏:
    /// ① 两个字段为 None 时**整键省略**——存量 `agent_flows.json` 与聊天侧流程快照
    ///    逐字节不变;② 旧 JSON(无这两个键)能反序列化;③ 有值时往返不丢。
    /// 空串 connection_id 按「未设置」处理(与 `sub_flow_ref` 同口径)。
    #[test]
    fn plan_step_connection_and_tool_rounds_are_additive_and_omitted_when_none() {
        // ① None → 两个键都不出现(存量流程 JSON 是 bytes 级契约)
        let step = PlanStep {
            id: "s1".into(),
            name: "起草".into(),
            enabled: true,
            goal: "g".into(),
            action: "direct".into(),
            generates: Some(true),
            ..Default::default()
        };
        let json = serde_json::to_string(&step).unwrap();
        assert!(!json.contains("connection_id"), "None 时不应落键: {json}");
        assert!(!json.contains("max_tool_rounds"), "None 时不应落键: {json}");

        // ② 旧 JSON(无这两个键)照常解析
        let old: PlanStep = serde_json::from_str(
            r#"{"id":"s1","name":"起草","enabled":true,"goal":"g","action":"direct"}"#,
        )
        .unwrap();
        assert_eq!(old.connection_id, None);
        assert_eq!(old.max_tool_rounds, None);
        assert_eq!(old.connection_ref(), None);

        // ③ 有值时往返不丢
        let custom: PlanStep = serde_json::from_str(
            r#"{"id":"s1","name":"起草","goal":"g","action":"direct","connection_id":"conn-b","max_tool_rounds":3}"#,
        )
        .unwrap();
        assert_eq!(custom.connection_ref(), Some("conn-b"));
        assert_eq!(custom.max_tool_rounds, Some(3));
        let back = serde_json::to_string(&custom).unwrap();
        assert!(back.contains(r#""connection_id":"conn-b""#), "往返: {back}");
        assert!(back.contains(r#""max_tool_rounds":3"#), "往返: {back}");

        // ④ 空白 id = 未设置(手改 JSON 的脏值不得当成「引用了空 id 的连接」)
        let blank: PlanStep =
            serde_json::from_str(r#"{"id":"s1","goal":"g","connection_id":"   "}"#).unwrap();
        assert_eq!(blank.connection_ref(), None);
    }
}
