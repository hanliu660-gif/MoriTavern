// Agent 原生生图工具 `generate_image`：
// 遵循视觉通道约定式返回 `{"text": "...", "images": [ImageRef]}`，
// 图像直接落盘至 DATA_DIR/images，执行器自动随 tool 消息渲染缩略图与回传模型。
use serde_json::json;
use std::sync::Arc;

use crate::models::types::{ToolContext, ToolDefinition};
use crate::services::image_gen::DirectGenerateInput;
use crate::tools::agent_tools::ToolDeps;
use crate::tools::registry::ToolRegistry;

pub const TOOL_NAME: &str = "generate_image";

pub fn register_image_gen_tool(registry: &ToolRegistry, deps: Arc<ToolDeps>) {
    registry.register(
        ToolDefinition {
            name: TOOL_NAME.into(),
            description: "根据画面描述生成一幅插画或配图，并直接落盘返回给用户展示。请尽量使用清晰具体的英文画面描述或 Danbooru 风格标签。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "prompt": {
                        "type": "string",
                        "description": "画面正向提示词（建议使用英文视觉描述或标签，可用 @角色名 引用外貌库）"
                    },
                    "negative_prompt": {
                        "type": "string",
                        "description": "可选负向提示词（需要规避的画面元素）"
                    },
                    "aspect": {
                        "type": "string",
                        "description": "可选画幅比例：2:3（竖图人像）、3:2（横图）、1:1（方图）、16:9（电影宽屏）、9:16（手机竖屏）"
                    },
                    "caption": {
                        "type": "string",
                        "description": "可选简短中文图注（不超过 18 字）"
                    }
                },
                "required": ["prompt"]
            }),
        },
        Arc::new(move |args: serde_json::Value, _ctx: ToolContext| {
            let deps = deps.clone();
            Box::pin(async move {
                if !deps.image_gen.is_enabled() {
                    return Err("生图功能当前未开启，请先在「综合设置 → 酒馆与创作 → 生图工作台」中开启并配置引擎。".to_string());
                }
                let input = illustration_request(&args)?;
                let caption = input.caption.clone();
                let res = deps
                    .image_gen
                    .generate_direct(input)
                    .await?;

                let text = format!(
                    "已生成插画「{}」（{}×{}，引擎 {}，种子 {}，耗时 {}ms）。",
                    caption.as_deref().unwrap_or("配图"),
                    res.item.width,
                    res.item.height,
                    res.item.provider,
                    res.item.seed,
                    res.item.elapsed_ms
                );
                Ok(json!({
                    "text": text,
                    "images": [res.image_ref]
                })
                .to_string())
            })
        }),
    );
}

fn illustration_request(args: &serde_json::Value) -> Result<DirectGenerateInput, String> {
    let prompt = args
        .get("prompt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if prompt.is_empty() {
        return Err("缺少 prompt（生图画面描述）".to_string());
    }
    let negative_prompt = args
        .get("negative_prompt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let aspect = args
        .get("aspect")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let caption = args
        .get("caption")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    Ok(DirectGenerateInput {
        prompt,
        negative_prompt,
        aspect,
        profile_id: None,
        style_id: None,
        seed: None,
        caption,
        // 模型没有代替用户确认消费的权限。
        confirmed_spend: false,
        job_id: None,
        ignore_references: false,
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_never_confirms_paid_generation() {
        for supplied in [true, false] {
            let input =
                illustration_request(&json!({"prompt":"forest", "confirmed_spend":supplied}))
                    .unwrap();
            assert!(!input.confirmed_spend);
        }
    }
}
