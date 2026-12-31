// 酒馆宏系统(SillyTavern 兼容):提示词与消息中的 {{...}} 宏展开引擎。
// 覆盖 ST 核心契约:
// - 四层流水线:预处理(<USER>/<BOT>) → 源码序递归解析 → 求值 → 后处理(else/trim/转义花括号)
// - 三种参数分隔符(:: 多参 / 空格单参 / : legacy 单参)与 strictArgs 参数个数校验
// - 嵌套宏内层先解 + 未知宏原样保留外壳(内层已求值)
// - 延迟参数解析条件宏 {{if}}...{{else}}...{{/if}}(支持块式/内联/顶层 else 切分/! 取反/比较运算)
// - Scoped 块宏 {{macro}}...{{/macro}} 与两步 trim+dedent(# 保留空白标志可关闭)
// - 18 个 local/global 变量宏 + .name/$name 简写运算符 + add 三级降级(数组 push > 字符串拼 > 数值加)
// - 确定性 {{pick}}、一次性消费 {{original}}、时间/随机/卡字段/会话/工具内建宏与 7 作用域宏族
use std::collections::HashMap;

mod builtins;
mod cond;
mod eval;
mod timefmt;
mod vars;

pub use timefmt::{format_datetime_with, humanize_duration_secs};

#[cfg(test)]
mod tests;

/// 宏展开上下文(一次请求构建消息时组装;变量 map 可写,展开后由引擎持久化)
pub struct MacroCtx<'a> {
    pub character_name: &'a str,
    pub character_description: &'a str,
    pub user_name: &'a str,
    /// 用户角色设定原文(USERPERSONA-1;已由装配层经 untrusted 包裹)
    pub user_description: &'a str,
    pub personality: &'a str,
    pub scenario: &'a str,
    /// 角色卡对话示例(CARD-1):`{{mes_example}}` 原样;`{{mes_example_block}}` 带标题。
    /// 引擎侧传值已经过 `untrusted_boundary("character_card.mes_example")` 包裹。
    pub mes_example: &'a str,
    /// 当前用户输入({{input}} 宏;显示层/无输入场景为空串)
    pub user_input: &'a str,
    /// 历史消息 [(role, content)](角色名消息 = assistant,用户消息 = user)
    pub history: &'a [(String, String)],
    /// 会话变量(key → value);setvar/addvar 写入,getvar 读取
    pub vars: &'a mut HashMap<String, String>,
    /// 酒馆助手变量树(assistant 插件 stat_data);Some 时 getvar/setvar/addvar 优先树路径
    pub assistant_vars: Option<&'a mut crate::parsing::assistant::AssistantVars>,
    /// 7 作用域变量(计划二);Some 时作用域宏族与 getvar/global 宏读合并视图,
    /// None 走既有逻辑(零行为变化)
    pub scopes: Option<&'a mut crate::parsing::scopes::ScopeVars>,
    /// 用户头像路径({{userAvatarPath}})
    pub user_avatar_path: &'a str,
    /// 角色头像路径({{charAvatarPath}})
    pub char_avatar_path: &'a str,
    /// 最后一条消息的总 swipe 数(1-based,供 {{lastSwipeId}})
    pub last_swipe_id: Option<usize>,
    /// 最后一条消息的当前激活 swipe 序号(1-based,供 {{currentSwipeId}})
    pub current_swipe_id: Option<usize>,
}

/// 扩展宏上下文(原生 ST 预设装配 / STscript 管道 / 世界书 Outlet / 确定性 pick 种子使用)。
/// 既有调用方无须改动 MacroCtx 字段即可零回归兼容。
#[derive(Default)]
pub struct MacroExt<'a> {
    /// 角色卡覆写 preset 时的原始提示词内容({{original}},单次展开内一次性消费)
    pub original: Option<&'a str>,
    /// 当前会话 ID(供 {{pick}} 确定性种子混合)
    pub chat_id: Option<&'a str>,
    /// 当前模型名({{model}})
    pub model: Option<&'a str>,
    /// 角色卡 system_prompt({{charPrompt}})
    pub char_prompt: Option<&'a str>,
    /// 角色卡 post_history_instructions({{charInstruction}})
    pub char_instruction: Option<&'a str>,
    /// 角色卡 creator_notes({{charCreatorNotes}} / {{creatorNotes}})
    pub char_creator_notes: Option<&'a str>,
    /// 角色卡首条开场白({{charFirstMessage}} / {{greeting}} / {{greeting::0}})
    pub char_first_message: Option<&'a str>,
    /// 角色卡备选开场白列表({{greeting::1}}, {{greeting::2}}, ...)
    pub alternate_greetings: &'a [String],
    /// 角色卡深度提示词 / 作者注({{charDepthPrompt}})
    pub char_depth_prompt: Option<&'a str>,
    /// 角色卡版本号({{charVersion}} / {{version}})
    pub char_version: Option<&'a str>,
    /// 世界书 Outlet 桶({{outlet::name}})
    pub outlets: Option<&'a HashMap<String, String>>,
    /// STscript 管道值({{pipe}})
    pub pipe: Option<&'a str>,
    /// 上下文上限({{maxContext}} / {{maxPrompt}})
    pub max_context: Option<usize>,
    /// 回复上限({{maxResponse}})
    pub max_response: Option<usize>,
    /// {{pick}} 重掷盐值(默认 0)
    pub pick_seed_salt: u64,
    /// 最近一次生成类型({{lastGenerationType}}: normal / continue / regenerate / swipe / quiet)
    pub last_generation_type: Option<&'a str>,
    /// 距离上一条用户消息的空闲时长({{idleDuration}} / {{idle_duration}})
    pub idle_duration: Option<&'a str>,
    /// 首条展示消息 ID({{firstDisplayedMessageId}})
    pub first_displayed_message_id: Option<usize>,
}

/// 从消息 `extra` 提取 1-based `(last_swipe_id, current_swipe_id)`(供 {{lastSwipeId}}/{{currentSwipeId}})。
pub fn extract_swipe_ids_from_extra(extra: &serde_json::Value) -> (Option<usize>, Option<usize>) {
    if let Some(swipes) = extra.get("swipes").and_then(|v| v.as_array()) {
        if !swipes.is_empty() {
            let total = swipes.len();
            let cur_zero = extra
                .get("swipe_id")
                .or_else(|| extra.get("swipe_index"))
                .and_then(|v| v.as_u64())
                .map(|n| (n as usize).min(total - 1))
                .unwrap_or(total - 1);
            return (Some(total), Some(cur_zero + 1));
        }
    }
    (Some(1), Some(1))
}

/// 仅用于消息显示的快速判断。涵盖 eval 的宏、旧标签、转义括号和后处理标记。
/// 其他消息照常进入原文历史，供后续的 lastMessage 等宏读取。
pub fn needs_display_expansion(text: &str) -> bool {
    text.contains("{{")
        || text.contains("<USER>")
        || text.contains("<BOT>")
        || text.contains(r"\{")
        || text.contains(r"\}")
        || text.contains(builtins::TRIM_MARKER)
        || text.contains(builtins::ELSE_MARKER)
}

/// 展开文本中的全部宏(ST 兼容四层流水线)
pub fn expand_macros(text: &str, ctx: &mut MacroCtx<'_>) -> String {
    let ext = MacroExt::default();
    expand_macros_with_ext(text, ctx, &ext, false)
}

/// 安全只读宏展开(历史消息/开场白发送给 LLM 前使用):
/// 展开 {{char}}/{{user}}/{{user_description}}/{{personality}}/{{scenario}}/{{newline}}/
/// {{trim}}/{{//注释}}/只读变量读取/只读条件判断等,绝不执行变更副作用,
/// 也不重算 {{time}}/{{datetime}}/{{random}}/{{roll}}(保持历史稳定与前缀缓存命中)。
pub fn expand_macros_readonly(text: &str, ctx: &mut MacroCtx<'_>) -> String {
    let ext = MacroExt::default();
    expand_macros_with_ext(text, ctx, &ext, true)
}

/// 带扩展上下文的宏展开(支持 {{original}}、{{outlet::...}}、{{pipe}}、{{pick}} 会话种子等)
pub fn expand_macros_with_ext(
    text: &str,
    ctx: &mut MacroCtx<'_>,
    ext: &MacroExt<'_>,
    readonly: bool,
) -> String {
    eval::run_pipeline(text, ctx, ext, readonly)
}

/// 专用于正则 `findRegex` 的只读宏展开(对齐 ST `substituteParamsExtended`):
/// - 全量大小写不敏感只读宏(`{{user}}`/`{{USER}}`/`{{char}}`/`{{CHAR}}`/`{{getvar::...}}`/`{{getglobalvar::...}}` 等)
/// - `escape_values = true` 时仅对顶层成功求值的宏输出执行 `regex::escape`,不破坏外围正则语法与内层嵌套参数
/// - 保留正则字面转义 `\{` / `\}`
pub fn expand_macros_readonly_for_regex(
    pattern: &str,
    ctx: &mut MacroCtx<'_>,
    escape_values: bool,
) -> String {
    let ext = MacroExt::default();
    eval::run_pipeline_for_regex(pattern, ctx, &ext, escape_values)
}
