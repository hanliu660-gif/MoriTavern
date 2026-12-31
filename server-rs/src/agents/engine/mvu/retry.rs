//! 手动重试只计算候选结果。生成阶段不写消息、会话变量、状态栏或变更记录。
use super::*;

impl AgentEngine {
    /// 用户确认一次只发起一轮分析。请求中的模型和温度只用于核对保存的设置。
    pub(crate) async fn preview_mvu_retry(
        &self,
        character_id: &str,
        history: &[MessageRecord],
        content: &str,
        base: Value,
        model: &str,
        temperature: Option<f64>,
    ) -> Result<(Value, Option<String>), &'static str> {
        let vars = AssistantVars::from_value(base);
        if vars.is_empty() {
            return Err("没有可供分析的起始变量。");
        }
        let (content, _) = parse_update_variable(content);
        let text = strip_status_bar_tag(&content);
        if text.trim().is_empty() {
            return Err("这条回复没有可分析的正文。");
        }

        let settings = self.settings_snapshot();
        let current = self.connector.read().await.clone();
        let configured = settings
            .mvu_model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let expected = configured.unwrap_or_else(|| current.model());
        let heat = settings.mvu_temperature.unwrap_or(0.3);
        if (!model.trim().is_empty() && model.trim() != expected)
            || temperature.is_some_and(|t| (heat - t).abs() > 1e-6)
        {
            return Err("变量模型设置已变化，请重新确认。");
        }
        let connector = status_call_connector(&current, configured);
        let params = GenerationParams {
            temperature: heat,
            top_p: settings.default_top_p,
            max_tokens: settings.default_max_tokens,
            stop: None,
            tools: mvu_status_tools(),
            tool_choice: crate::models::types::ToolChoice::Auto,
            max_tool_rounds: None,
            connection_id: None,
            parallel_tool_calls: None,
            response_format: None,
            reasoning_effort: None,
        };
        let contract = self.load_character_contract(character_id);
        let messages = status_call_messages(
            history,
            &text,
            &vars,
            contract.as_ref(),
            history.len() as u64,
        );
        // 不复用自动生成中的空输出重试、消息写入和事件推送。
        let (_cancel, abort) = watch::channel(false);
        let result = generate_status_call(&connector, &messages, &params, &abort)
            .await
            .map_err(|_| "变量模型请求失败，原回复和变量已保留。")?;
        apply_preview(vars, result, contract.as_ref())
    }
}

fn apply_preview(
    mut vars: AssistantVars,
    result: StatusCallOutput,
    contract: Option<&crate::contracts::Contract>,
) -> Result<(Value, Option<String>), &'static str> {
    const INVALID: &str = "变量模型返回的更新不完整，原变量已保留。";
    if result.incomplete {
        return Err(INVALID);
    }

    let mut ops = Vec::new();
    let mut status = None;
    if result.tool_calls.is_empty() {
        (_, ops) = parse_update_variable(&result.text);
        status = extract_status_bar(&result.text);
    } else {
        let mut seen = std::collections::HashSet::new();
        for call in &result.tool_calls {
            if !seen.insert(&call.id) {
                return Err(INVALID);
            }
            let args = serde_json::from_str::<Value>(&call.arguments).map_err(|_| INVALID)?;
            match call.name.as_str() {
                "update_variables" => {
                    let patches = args.get("patches").ok_or(INVALID)?;
                    let parsed = parse_patch_array(patches).ok_or(INVALID)?;
                    if patches
                        .as_array()
                        .is_some_and(|raw| raw.len() != parsed.len())
                    {
                        return Err(INVALID);
                    }
                    ops.extend(parsed);
                }
                "update_status_bar" => {
                    status = args
                        .get("text")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                }
                _ => return Err(INVALID),
            }
        }
    }
    if ops.is_empty() {
        return Err("模型没有返回可用的变量更新，原变量已保留。");
    }
    let mut gated = crate::contracts::gate_assistant_patches_detailed(contract, &ops, "agent");
    if !gated.pending.is_empty() || !gated.rejected.is_empty() || gated.applied.is_empty() {
        return Err("变量更新未全部通过角色规则检查，原变量已保留。");
    }
    // 先按原始路径做契约校验，再处理旧卡的 [值, 说明] 叶子。
    // 支持模型直接写 /hp 和明确写 /hp/0，普通数组不拆。
    for patch in &mut gated.applied {
        let path = match patch {
            PatchOp::Delta { path, .. } => path,
            PatchOp::Replace { path, value, .. } if !is_described(value) => path,
            _ => continue,
        };
        if vars.get_value(path).is_some_and(is_described) {
            use crate::parsing::assistant::{format_json_pointer, split_path};
            let mut segments = split_path(path);
            segments.push("0".to_string());
            *path = format_json_pointer(&segments);
        }
    }
    vars.apply_patches(&gated.applied).map_err(|_| INVALID)?;
    if vars.is_empty() {
        return Err(INVALID);
    }
    Ok((vars.tree().clone(), status))
}

fn is_described(v: &Value) -> bool {
    v.as_array()
        .is_some_and(|a| a.len() == 2 && a[1].is_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(patches: Value) -> StatusCallOutput {
        StatusCallOutput {
            text: String::new(),
            tool_calls: vec![ToolCallArgs {
                id: "a".into(),
                name: "update_variables".into(),
                arguments: json!({"patches": patches}).to_string(),
            }],
            usage: TokenUsage::default(),
            incomplete: false,
        }
    }

    #[test]
    fn wrapped_leaf_delta_and_replace_preserve_descriptions_and_arrays() {
        let vars = AssistantVars::from_value(json!({
            "hero":{"hp":[8,"生命"],"name":["a","昵称"]}, "items":[1,2,3]
        }));
        let result = output(json!([
            {"op":"delta","path":"/hero/hp","value":-2},
            {"op":"replace","path":"/hero/name","value":"b"},
            {"op":"delta","path":"/items/1","value":2}
        ]));
        let (tree, _) = apply_preview(vars, result, None).unwrap();
        assert_eq!(tree["hero"]["hp"], json!([6.0, "生命"]));
        assert_eq!(tree["hero"]["name"], json!(["b", "昵称"]));
        assert_eq!(tree["items"], json!([1, 4.0, 3]));
    }

    #[test]
    fn incomplete_invalid_or_repeated_tool_calls_have_no_candidate() {
        let vars = AssistantVars::from_value(json!({"hp":8,"name":"a"}));
        let delta = json!({"op":"delta","path":"/hp","value":-2});
        let mut incomplete = output(json!([delta]));
        incomplete.incomplete = true;
        assert!(apply_preview(vars.clone(), incomplete, None).is_err());
        let mut duplicate = output(json!([delta]));
        duplicate.tool_calls.push(duplicate.tool_calls[0].clone());
        assert!(apply_preview(vars.clone(), duplicate, None).is_err());
        let invalid = output(json!([delta, {"op":"delta","path":"/name","value":-1}]));
        assert!(apply_preview(vars.clone(), invalid, None).is_err());
        let mut empty = output(json!([]));
        empty.tool_calls.clear();
        empty.text = "<StatusBar>提示</StatusBar>".to_string();
        assert!(apply_preview(vars, empty, None).is_err());
    }

    #[test]
    fn legacy_text_protocol_uses_same_candidate_tree_and_status() {
        let vars = AssistantVars::from_value(json!({"hero":{"hp":[8,"生命"]}}));
        let mut result = output(json!([]));
        result.tool_calls.clear();
        result.text = r#"<UpdateVariable><JSONPatch>[{"op":"delta","path":"/hero/hp/0","value":-2}]</JSONPatch></UpdateVariable><StatusBar>完成</StatusBar>"#.into();
        let (tree, status) = apply_preview(vars, result, None).unwrap();
        assert_eq!(tree["hero"]["hp"], json!([6.0, "生命"]));
        assert_eq!(status.as_deref(), Some("完成"));
    }
}
