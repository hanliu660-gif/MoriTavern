// OpenAI Chat Completions 与 Responses 方言请求体构造与消息/图像转换。
use crate::models::types::{GenerationParams, LlmMessage};
use serde_json::{json, Value};

/// 本消息可下发的图像:能力位打开 + data_url 已解析(空 data_url 是解析失败的兜底剔除)。
pub(super) fn usable_images(
    m: &LlmMessage,
    caps: crate::connectors::ConnectorCapabilities,
) -> Vec<&crate::models::types::ImageRef> {
    if !caps.supports_vision {
        return Vec::new();
    }
    m.images.iter().filter(|i| !i.data_url.is_empty()).collect()
}

/// 拆 `data:<mime>;base64,<payload>`(仅 anthropic 需要裸 base64 段;失败返回 None)
pub(super) fn split_data_url(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    let mime = meta.strip_suffix(";base64")?;
    Some((mime, payload))
}

/// chat 方言的 content 落位:无图 = 纯字符串(与既有行为逐字节一致);
/// 有图 = parts 数组(text 仅非空时出现 + image_url data URL)。
fn insert_chat_content(
    obj: &mut serde_json::Map<String, Value>,
    content: &str,
    images: &[&crate::models::types::ImageRef],
) {
    if images.is_empty() {
        obj.insert("content".into(), json!(content));
        return;
    }
    let mut parts: Vec<Value> = Vec::new();
    if !content.is_empty() {
        parts.push(json!({ "type": "text", "text": content }));
    }
    for img in images {
        // 拆分产物带标注(大图总览/行-列):以 text part 紧贴图像之前输出(D3)
        if let Some(label) = &img.label {
            parts.push(json!({ "type": "text", "text": label }));
        }
        parts.push(json!({ "type": "image_url", "image_url": { "url": img.data_url } }));
    }
    obj.insert("content".into(), Value::Array(parts));
}

/// 工具图像 → chat content parts(修复批次):label 紧贴图像之前;词表为 chat 的
/// `text` / `image_url`。仅在能力位打开且有 data_url 时调用(调用方已过滤)。
fn push_tool_image_parts(parts: &mut Vec<Value>, images: &[&crate::models::types::ImageRef]) {
    for img in images {
        if let Some(label) = &img.label {
            parts.push(json!({ "type": "text", "text": label }));
        }
        parts.push(json!({ "type": "image_url", "image_url": { "url": img.data_url } }));
    }
}

/// 工具组结束:如本轮工具返回了图像,追加一条 user 消息承载(chat 契约的 tool
/// 消息 content 只接受字符串/文本 part,图像必须落在 user 消息——修复批次)。
fn flush_tool_images(out: &mut Vec<Value>, pending: &mut Vec<Value>) {
    if pending.is_empty() {
        return;
    }
    let mut parts = vec![json!({ "type": "text", "text": "（本轮工具调用返回的图像）" })];
    parts.append(pending);
    out.push(json!({ "role": "user", "content": Value::Array(parts) }));
}

/// 工具图像 → responses input 项(词表为 `input_text` / `input_image`)
fn push_tool_image_items(parts: &mut Vec<Value>, images: &[&crate::models::types::ImageRef]) {
    for img in images {
        if let Some(label) = &img.label {
            parts.push(json!({ "type": "input_text", "text": label }));
        }
        parts.push(json!({ "type": "input_image", "image_url": img.data_url }));
    }
}

/// 工具组结束:responses 侧同款兜底——`function_call_output.output` 只承载文本,
/// 图像累积后追加一条 user 输入项(与 chat 同策略,避免依赖各端对输出内图像的支持)
fn flush_tool_image_items(input: &mut Vec<Value>, pending: &mut Vec<Value>) {
    if pending.is_empty() {
        return;
    }
    let mut parts = vec![json!({ "type": "input_text", "text": "（本轮工具调用返回的图像）" })];
    parts.append(pending);
    input.push(json!({ "role": "user", "content": Value::Array(parts) }));
}

/// chat-completions 请求体(自 generate_stream 原样提取,行为逐字节不变)
pub(super) fn build_chat_body(
    model: &str,
    messages: &[LlmMessage],
    params: &GenerationParams,
    caps: crate::connectors::ConnectorCapabilities,
) -> Value {
    let mut body = json!({
        "model": model,
        "messages": to_openai_messages(messages, caps),
        "stream": true,
        "temperature": params.temperature,
        "top_p": params.top_p,
        "max_tokens": params.max_tokens,
    });
    // 让上游在流末尾下发 usage(OpenAI 需要;DeepSeek 默认下发,重复声明无副作用)。
    // 仅在 PG 防路由洁净线协议模式下省略,对齐极简 6 字段 Chat Completions 载荷(防部分中转改道)。
    if !super::route_probe::should_omit_stream_options() {
        body["stream_options"] = json!({ "include_usage": true });
    }
    if let Some(stop) = &params.stop {
        if !stop.is_empty() {
            body["stop"] = json!(stop);
        }
    }
    // 结构化输出:意图 + 能力位满足且未下发工具时启用(与 tools 同发易触发上游 400 或抑制 function calling)
    let has_active_tools =
        !params.tools.is_empty() && params.tool_choice != crate::models::types::ToolChoice::None;
    if params.response_format == Some(crate::models::types::ResponseFormat::Json)
        && caps.supports_structured_output
        && !has_active_tools
    {
        body["response_format"] = json!({ "type": "json_object" });
    }
    if !params.tools.is_empty() {
        // OpenAI function calling 标准格式:{"type":"function","function":{name,description,parameters}}
        // 部分兼容后端严格要求 type 字段,缺省会 400
        body["tools"] = Value::Array(
            params
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.parameters,
                        }
                    })
                })
                .collect(),
        );
        // tool_choice:按 GenerationParams 策略序列化(默认 auto,保持原行为);
        // 支持 none(禁止调用)/ required(强制调用至少一个)/ function(name)(指定工具)
        body["tool_choice"] = match &params.tool_choice {
            crate::models::types::ToolChoice::Auto => Value::from("auto"),
            crate::models::types::ToolChoice::None => Value::from("none"),
            crate::models::types::ToolChoice::Required => Value::from("required"),
            crate::models::types::ToolChoice::Function(name) => json!({
                "type": "function",
                "function": { "name": name }
            }),
        };
        // 并行工具调用开关:仅在显式指定时下发(缺省让后端自行决定)
        if let Some(parallel) = params.parallel_tool_calls {
            body["parallel_tool_calls"] = Value::from(parallel);
        }
    }
    body
}

/// responses 请求体映射:头部 system→instructions(动态尾部/位开中途 system 并入 user 保缓存),
/// tools 扁平格式,max_tokens→max_output_tokens,不下发 stop,仅无活跃 tools 时下发 text.format。
pub(super) fn build_responses_body(
    model: &str,
    messages: &[LlmMessage],
    params: &GenerationParams,
    caps: crate::connectors::ConnectorCapabilities,
) -> Value {
    let mut instructions: Vec<String> = Vec::new();
    let mut input: Vec<Value> = Vec::new();
    let mut pending_tool_images: Vec<Value> = Vec::new();
    let mut seen_non_system = false;
    for m in messages {
        if m.role == "tool" {
            seen_non_system = true;
            input.push(json!({
                "type": "function_call_output",
                "call_id": m.tool_call_id.clone().unwrap_or_default(),
                "output": m.content,
            }));
            push_tool_image_items(&mut pending_tool_images, &usable_images(m, caps));
            continue;
        }
        flush_tool_image_items(&mut input, &mut pending_tool_images);
        match m.role.as_str() {
            "system" => {
                if !m.content.is_empty() {
                    if seen_non_system && caps.supports_mid_conversation_system {
                        input.push(json!({ "role": "user", "content": m.content }));
                    } else if seen_non_system
                        && (super::anthropic::is_dynamic_tail_system(&m.content)
                            || input
                                .last()
                                .and_then(|x| x.get("role"))
                                .and_then(Value::as_str)
                                == Some("user"))
                    {
                        super::anthropic::append_responses_user(&mut input, &m.content);
                    } else {
                        instructions.push(m.content.clone());
                    }
                }
            }
            "assistant" => {
                seen_non_system = true;
                if !m.content.is_empty() {
                    input.push(json!({ "role": "assistant", "content": m.content }));
                }
                if let Some(calls) = &m.tool_calls {
                    for c in calls {
                        input.push(json!({
                            "type": "function_call",
                            "call_id": c.id,
                            "name": c.name,
                            "arguments": c.arguments,
                        }));
                    }
                }
            }
            _ => {
                seen_non_system = true;
                // user 消息:有图 → content parts(input_text + input_image data URL);
                // 无图 → 纯字符串(与既有行为逐字节一致)
                let images = usable_images(m, caps);
                if images.is_empty() {
                    input.push(json!({ "role": "user", "content": m.content }));
                } else {
                    let mut parts: Vec<Value> = Vec::new();
                    if !m.content.is_empty() {
                        parts.push(json!({ "type": "input_text", "text": m.content }));
                    }
                    for img in images {
                        // 拆分产物带标注(大图总览/行-列):text 项紧贴图像之前(D3)
                        if let Some(label) = &img.label {
                            parts.push(json!({ "type": "input_text", "text": label }));
                        }
                        parts.push(json!({ "type": "input_image", "image_url": img.data_url }));
                    }
                    input.push(json!({ "role": "user", "content": parts }));
                }
            }
        }
    }
    flush_tool_image_items(&mut input, &mut pending_tool_images);
    let mut body = json!({
        "model": model,
        "input": input,
        "stream": true,
        "temperature": params.temperature,
        "top_p": params.top_p,
        "max_output_tokens": params.max_tokens,
    });
    if !instructions.is_empty() {
        body["instructions"] = Value::String(instructions.join("\n\n"));
    }
    let has_active_tools =
        !params.tools.is_empty() && params.tool_choice != crate::models::types::ToolChoice::None;
    if params.response_format == Some(crate::models::types::ResponseFormat::Json)
        && caps.supports_structured_output
        && !has_active_tools
    {
        body["text"] = json!({ "format": { "type": "json_object" } });
    }
    if !params.tools.is_empty() {
        body["tools"] = Value::Array(
            params
                .tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    })
                })
                .collect(),
        );
        body["tool_choice"] = match &params.tool_choice {
            crate::models::types::ToolChoice::Auto => Value::from("auto"),
            crate::models::types::ToolChoice::None => Value::from("none"),
            crate::models::types::ToolChoice::Required => Value::from("required"),
            crate::models::types::ToolChoice::Function(name) => json!({
                "type": "function",
                "name": name
            }),
        };
        if let Some(parallel) = params.parallel_tool_calls {
            body["parallel_tool_calls"] = Value::from(parallel);
        }
    }
    body
}

/// LlmMessage → OpenAI 兼容 messages 数组(处理 assistant.tool_calls 与 role=tool;
/// 图像仅在能力位打开且有 data_url 时以 parts 数组下发)。
///
/// 工具图像落位(2026-10-02 修复批次):chat 契约的 `tool` 消息 content 只接受
/// 字符串/文本 part,带 `image_url` part 是非法输入(严格后端整轮 400)。故 tool
/// 消息恒为纯文本,图像(含拆分标注)累积后在本轮工具组**末尾**追加一条 user
/// 消息承载——中间不得插入其它角色:契约要求 assistant(tool_calls) 之后紧跟全部
/// tool 结果。无工具图像的形状与改造前逐字节一致。
pub(super) fn to_openai_messages(
    messages: &[LlmMessage],
    caps: crate::connectors::ConnectorCapabilities,
) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::with_capacity(messages.len());
    let mut pending_tool_images: Vec<Value> = Vec::new();
    for m in messages {
        if m.role == "tool" {
            let mut obj = serde_json::Map::new();
            obj.insert("role".into(), json!("tool"));
            obj.insert(
                "tool_call_id".into(),
                json!(m.tool_call_id.clone().unwrap_or_default()),
            );
            obj.insert("content".into(), json!(m.content));
            out.push(Value::Object(obj));
            push_tool_image_parts(&mut pending_tool_images, &usable_images(m, caps));
            continue;
        }
        flush_tool_images(&mut out, &mut pending_tool_images);
        let mut obj = serde_json::Map::new();
        obj.insert("role".into(), json!(m.role));
        let images = usable_images(m, caps);
        if let Some(calls) = &m.tool_calls {
            obj.insert(
                "content".into(),
                if m.content.is_empty() {
                    Value::Null
                } else {
                    json!(m.content)
                },
            );
            // DeepSeek 系后端要求思考模式多轮调用时回传 reasoning_content,否则 400
            if let Some(rc) = &m.reasoning_content {
                if !rc.is_empty() {
                    obj.insert("reasoning_content".into(), json!(rc));
                }
            }
            obj.insert(
                "tool_calls".into(),
                Value::Array(
                    calls
                        .iter()
                        .map(|tc| {
                            json!({
                                "id": tc.id,
                                "type": "function",
                                "function": { "name": tc.name, "arguments": tc.arguments }
                            })
                        })
                        .collect(),
                ),
            );
        } else {
            insert_chat_content(&mut obj, &m.content, &images);
        }
        out.push(Value::Object(obj));
    }
    flush_tool_images(&mut out, &mut pending_tool_images);
    out
}
