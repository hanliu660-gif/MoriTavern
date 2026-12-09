// ComfyUI 工作流生图适配器：
//   - 支持两种注入模式：
//     1) 节点绑定表（ComfyNodeBindings，支持 AI 智能节点绑定结果）直接精确写入 JSON 节点字段；
//     2) 占位符替换（{{prompt}} / {{negative}} / {{width}} / {{height}} / {{seed}} / {{steps}} / {{cfg}} / {{denoise}}）
//   - POST /prompt 提交 → GET /history/{prompt_id} 轮询（响应取消信号）→ GET /view 拉取图像
//   - 透传 node_errors 方便用户一键排错
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::watch;

use super::{build_http_client, GenerateOutput, GenerateRequest};
use crate::services::image_gen::config::{
    ComfyNodeBindings, ComfyWorkflowTemplate, ImageGenProfile,
};

fn trim_base(url: &str) -> String {
    let t = url.trim().trim_end_matches('/');
    if t.is_empty() {
        "http://127.0.0.1:8188".to_string()
    } else {
        t.to_string()
    }
}

pub async fn generate(
    profile: &ImageGenProfile,
    req: &GenerateRequest,
    mut cancel: watch::Receiver<bool>,
) -> Result<GenerateOutput, String> {
    let tpl = req.comfy_workflow.as_ref().ok_or_else(|| {
        "ComfyUI 引擎需要先在工作台导入并绑定一个 API Format 工作流模板".to_string()
    })?;
    let base = trim_base(&profile.base_url);
    let client = build_http_client(120)?;

    let mut uploaded_image_name: Option<String> = None;
    let mut uploaded_mask_name: Option<String> = None;
    if let Some(init_bytes) = &req.init_image {
        uploaded_image_name =
            Some(upload_comfy_image(&client, &base, "kedai_init.png", init_bytes).await?);
    }
    if let Some(mask_bytes) = &req.mask_image {
        uploaded_mask_name =
            Some(upload_comfy_image(&client, &base, "kedai_mask.png", mask_bytes).await?);
    }

    let workflow_obj = build_prompt_graph(
        tpl,
        profile,
        req,
        uploaded_image_name.as_deref(),
        uploaded_mask_name.as_deref(),
    )?;

    let client_id = uuid::Uuid::new_v4().to_string();
    let submit_url = format!("{base}/prompt");
    let mut submit_req = client.post(&submit_url).json(&json!({
        "prompt": workflow_obj,
        "client_id": client_id,
    }));
    if !profile.api_key.trim().is_empty() {
        submit_req = submit_req.bearer_auth(profile.api_key.trim());
    }

    let submit_resp = tokio::select! {
        r = submit_req.send() => r.map_err(|e| format!("提交 ComfyUI 工作流失败({submit_url}): {e}"))?,
        _ = cancel.changed() => return Err("生图任务已取消".to_string()),
    };
    let status = submit_resp.status();
    let submit_text = submit_resp
        .text()
        .await
        .map_err(|e| format!("读取 ComfyUI 提交响应失败: {e}"))?;
    let submit_json: Value = serde_json::from_str(&submit_text)
        .map_err(|e| format!("解析 ComfyUI 提交响应失败(HTTP {}): {e}", status.as_u16()))?;

    if !status.is_success()
        || submit_json
            .get("node_errors")
            .and_then(|v| v.as_object())
            .is_some_and(|m| !m.is_empty())
    {
        let node_err = submit_json
            .get("node_errors")
            .or_else(|| submit_json.get("error"))
            .map(|v| v.to_string())
            .unwrap_or_else(|| submit_text.chars().take(320).collect());
        return Err(format!("ComfyUI 工作流报错: {node_err}"));
    }

    let prompt_id = submit_json
        .get("prompt_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "ComfyUI 未返回 prompt_id".to_string())?
        .to_string();

    // 轮询 /history/{prompt_id}，遵循 profile.timeout_secs（30..=900s），每 700ms 一次，支持即时取消
    let poll_secs = profile.timeout_secs.clamp(30, 900);
    let history_url = format!("{base}/history/{prompt_id}");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(poll_secs);
    let (filename, subfolder, img_type) = loop {
        if *cancel.borrow() {
            let _ = client.post(format!("{base}/interrupt")).send().await;
            return Err("生图任务已取消".to_string());
        }
        if tokio::time::Instant::now() > deadline {
            return Err(format!("ComfyUI 轮询超时（{poll_secs} 秒未完成出图）"));
        }

        let mut hist_req = client.get(&history_url);
        if !profile.api_key.trim().is_empty() {
            hist_req = hist_req.bearer_auth(profile.api_key.trim());
        }
        if let Ok(resp) = hist_req.send().await {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>().await {
                    if let Some(entry) = val.get(&prompt_id) {
                        if let Some(status_str) =
                            entry.pointer("/status/status_str").and_then(|v| v.as_str())
                        {
                            if status_str == "error" {
                                let msg = entry
                                    .pointer("/status/messages")
                                    .map(|v| v.to_string())
                                    .unwrap_or_else(|| "节点执行失败".to_string());
                                return Err(format!("ComfyUI 执行失败: {msg}"));
                            }
                        }
                        if let Some(found) = find_first_output_image(entry) {
                            break found;
                        }
                    }
                }
            }
        }

        tokio::select! {
            _ = tokio::time::sleep(Duration::from_millis(700)) => {}
            _ = cancel.changed() => {
                let _ = client.post(format!("{base}/interrupt")).send().await;
                return Err("生图任务已取消".to_string());
            }
        }
    };

    // 从 /view 拉取实际图片字节
    let mut view_req = client.get(format!("{base}/view")).query(&[
        ("filename", filename.as_str()),
        ("subfolder", subfolder.as_str()),
        ("type", img_type.as_str()),
    ]);
    if !profile.api_key.trim().is_empty() {
        view_req = view_req.bearer_auth(profile.api_key.trim());
    }
    let view_resp = view_req
        .send()
        .await
        .map_err(|e| format!("拉取 ComfyUI 产物失败: {e}"))?;
    if !view_resp.status().is_success() {
        return Err(format!(
            "拉取 ComfyUI 产物失败 HTTP {}",
            view_resp.status().as_u16()
        ));
    }
    let bytes = view_resp
        .bytes()
        .await
        .map(|b| b.to_vec())
        .map_err(|e| format!("读取 ComfyUI 图像字节失败: {e}"))?;

    Ok(GenerateOutput {
        bytes,
        mime: String::new(),
        width: req.width,
        height: req.height,
        seed: req.seed,
        provider_label: profile.name.clone(),
        model_used: tpl.name.clone(),
    })
}

/// 将占位符与节点绑定注入 ComfyUI API Workflow JSON（自动 JSON 安全转义）。
pub fn build_prompt_graph(
    tpl: &ComfyWorkflowTemplate,
    profile: &ImageGenProfile,
    req: &GenerateRequest,
    uploaded_image: Option<&str>,
    uploaded_mask: Option<&str>,
) -> Result<Value, String> {
    let mut graph: Value = serde_json::from_str(&tpl.workflow_json)
        .map_err(|e| format!("ComfyUI 工作流 JSON 格式无效: {e}"))?;

    // 1. 递归替换字符串值中的 {{placeholder}}（保证字符串内引号/换行不破坏 JSON 结构）
    replace_placeholders_in_value(&mut graph, profile, req, uploaded_image, uploaded_mask);

    // 2. 应用节点级精确绑定（AI 自动绑定 / 手工绑定）
    apply_bindings(
        &mut graph,
        &tpl.bindings,
        profile,
        req,
        uploaded_image,
        uploaded_mask,
    );

    Ok(graph)
}

fn replace_placeholders_in_value(
    val: &mut Value,
    profile: &ImageGenProfile,
    req: &GenerateRequest,
    uploaded_image: Option<&str>,
    uploaded_mask: Option<&str>,
) {
    match val {
        Value::String(s) => {
            if s == "{{width}}" {
                *val = json!(req.width);
                return;
            }
            if s == "{{height}}" {
                *val = json!(req.height);
                return;
            }
            if s == "{{seed}}" {
                *val = json!(req.seed);
                return;
            }
            if s == "{{steps}}" {
                *val = json!(profile.steps);
                return;
            }
            if s == "{{cfg}}" {
                *val = json!(profile.cfg_scale);
                return;
            }
            if s == "{{denoise}}" {
                *val = json!(req.denoising_strength.unwrap_or(1.0));
                return;
            }
            if s.contains("{{") {
                let mut replaced = s
                    .replace("{{prompt}}", &req.prompt)
                    .replace("{{negative}}", &req.negative_prompt)
                    .replace("{{width}}", &req.width.to_string())
                    .replace("{{height}}", &req.height.to_string())
                    .replace("{{seed}}", &req.seed.to_string())
                    .replace("{{steps}}", &profile.steps.to_string())
                    .replace("{{cfg}}", &profile.cfg_scale.to_string());
                if let Some(img) = uploaded_image {
                    replaced = replaced.replace("{{image}}", img);
                }
                if let Some(msk) = uploaded_mask {
                    replaced = replaced.replace("{{mask}}", msk);
                }
                *s = replaced;
            }
        }
        Value::Array(arr) => {
            for item in arr {
                replace_placeholders_in_value(item, profile, req, uploaded_image, uploaded_mask);
            }
        }
        Value::Object(map) => {
            for (_, v) in map.iter_mut() {
                replace_placeholders_in_value(v, profile, req, uploaded_image, uploaded_mask);
            }
        }
        _ => {}
    }
}

fn apply_bindings(
    graph: &mut Value,
    b: &ComfyNodeBindings,
    profile: &ImageGenProfile,
    req: &GenerateRequest,
    uploaded_image: Option<&str>,
    uploaded_mask: Option<&str>,
) {
    set_node_input(
        graph,
        &b.positive_node,
        &b.positive_field,
        json!(req.prompt),
    );
    set_node_input(
        graph,
        &b.negative_node,
        &b.negative_field,
        json!(req.negative_prompt),
    );
    set_node_input(graph, &b.width_node, &b.width_field, json!(req.width));
    set_node_input(graph, &b.height_node, &b.height_field, json!(req.height));
    set_node_input(graph, &b.seed_node, &b.seed_field, json!(req.seed));
    set_node_input(graph, &b.steps_node, &b.steps_field, json!(profile.steps));
    set_node_input(graph, &b.cfg_node, &b.cfg_field, json!(profile.cfg_scale));
    if let Some(img) = uploaded_image {
        set_node_input(graph, &b.image_node, &b.image_field, json!(img));
    }
    if let Some(msk) = uploaded_mask {
        set_node_input(graph, &b.mask_node, &b.mask_field, json!(msk));
    }
    if let Some(d) = req.denoising_strength {
        set_node_input(graph, &b.denoise_node, &b.denoise_field, json!(d));
    }
}

fn set_node_input(graph: &mut Value, node_id: &str, field: &str, value: Value) {
    let nid = node_id.trim();
    let fld = field.trim();
    if nid.is_empty() || fld.is_empty() {
        return;
    }
    if let Some(inputs) = graph
        .get_mut(nid)
        .and_then(|n| n.get_mut("inputs"))
        .and_then(|i| i.as_object_mut())
    {
        inputs.insert(fld.to_string(), value);
    }
}

fn find_first_output_image(history_entry: &Value) -> Option<(String, String, String)> {
    let outputs = history_entry.get("outputs")?.as_object()?;
    for (_, node_out) in outputs {
        if let Some(images) = node_out.get("images").and_then(|v| v.as_array()) {
            for img in images {
                if let Some(fname) = img.get("filename").and_then(|v| v.as_str()) {
                    let subfolder = img
                        .get("subfolder")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let kind = img
                        .get("type")
                        .and_then(|v| v.as_str())
                        .unwrap_or("output")
                        .to_string();
                    return Some((fname.to_string(), subfolder, kind));
                }
            }
        }
    }
    None
}

async fn upload_comfy_image(
    client: &reqwest::Client,
    base: &str,
    filename: &str,
    bytes: &[u8],
) -> Result<String, String> {
    // 使用轻量 multipart/form-data 手工构造（避免给 reqwest 增 multipart 依赖）
    let boundary = format!("----KedaiBoundary{}", uuid::Uuid::new_v4().simple());
    let mut body: Vec<u8> = Vec::with_capacity(bytes.len() + 512);
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"overwrite\"\r\n\r\ntrue\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"image\"; filename=\"{filename}\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let url = format!("{base}/upload/image");
    let resp = client
        .post(&url)
        .header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(body)
        .send()
        .await
        .map_err(|e| format!("上传图像至 ComfyUI 失败: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "ComfyUI /upload/image 返回 HTTP {}",
            resp.status().as_u16()
        ));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("解析 ComfyUI 上传响应失败: {e}"))?;
    val.get("name")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| "ComfyUI 上传响应缺少 name".to_string())
}

pub async fn probe(profile: &ImageGenProfile) -> Result<Value, String> {
    let base = trim_base(&profile.base_url);
    let client = build_http_client(10)?;
    let mut req = client.get(format!("{base}/system_stats"));
    if !profile.api_key.trim().is_empty() {
        req = req.bearer_auth(profile.api_key.trim());
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("无法连接 ComfyUI ({base}): {e}"))?;
    let status = resp.status();
    let ok = status.is_success();
    Ok(json!({
        "ok": ok,
        "http_status": status.as_u16(),
        "message": if ok { "ComfyUI 服务连通正常".to_string() } else { format!("ComfyUI 返回 HTTP {}", status.as_u16()) }
    }))
}
