use super::*;
use crate::models::types::MessageRecord;
use crate::parsing::assistant::{
    AssistantVars, CharacterCtx, InjectedPrompt, QuickReplyCtx, RenderCtxData,
};
use crate::parsing::world_book::WorldEntry;
use serde_json::json;

fn entry(comment: &str, content: &str) -> WorldEntry {
    WorldEntry {
        id: 0,
        comment: comment.to_string(),
        keys: vec![],
        keys_secondary: vec![],
        regex: None,
        use_regex: false,
        content: content.to_string(),
        constant: false,
        enabled: true,
        position: 0,
        depth: 4,
        scan_depth: None,
        order: 100,
        case_sensitive: false,
        sticky: 0,
        cooldown: 0,
        probability: 100,
        use_probability: false,
        role: None,
        decorators: Vec::new(),
        st: Default::default(),
    }
}

fn message(role: &str, content: &str) -> MessageRecord {
    MessageRecord {
        id: 0,
        session_id: "s".into(),
        role: role.into(),
        content: content.into(),
        extra: Value::Null,
        created_at: "".into(),
    }
}

/// 带上下文的渲染辅助:构建 RenderCtx(指定数据源与初始变量树),渲染并返回 (输出, 登记注入清单)
#[allow(clippy::too_many_arguments)]
fn render_with(
    tpl: &str,
    character: Option<CharacterCtx>,
    entries: Vec<WorldEntry>,
    history: Vec<MessageRecord>,
    qrs: Vec<QuickReplyCtx>,
    presets: Vec<crate::parsing::assistant::PresetPromptCtx>,
    init_vars: serde_json::Value,
) -> (String, Vec<InjectedPrompt>) {
    let mut vars = AssistantVars::from_value(init_vars);
    let mut ctx = crate::parsing::assistant::RenderCtx {
        vars: &mut vars,
        data: RenderCtxData {
            character: character.as_ref(),
            world_entries: if entries.is_empty() {
                None
            } else {
                Some(leak_slice(entries))
            },
            history: if history.is_empty() {
                None
            } else {
                Some(leak_slice(history))
            },
            quick_replies: if qrs.is_empty() {
                None
            } else {
                Some(leak_slice(qrs))
            },
            preset_prompts: if presets.is_empty() {
                None
            } else {
                Some(leak_slice(presets))
            },
            scopes: None,
            injected: Vec::new(),
        },
    };
    let out = crate::parsing::assistant::render_assistant_content_with(tpl, &mut ctx);
    let injected = std::mem::take(&mut ctx.data.injected);
    (out, injected)
}

/// 泄漏 Vec 为切片(测试专用:一次性数据,生命周期足够)
fn leak_slice<T>(v: Vec<T>) -> &'static [T] {
    Box::leak(v.into_boxed_slice())
}

/// getwi 在世界书中按 comment 查找并嵌套渲染(内容中的 EJS 生效)
#[test]
fn getwi_finds_entry_and_nested_renders() {
    let mut entry_a = entry("地点", "图书馆很安静");
    entry_a.id = 1;
    let entry_b = entry("联动", "<%= getwi('地点') %> 与 <%= getvar('好感度') %>");
    let mut vars = AssistantVars::new();
    vars.set("好感度", json!(150));
    let (out, _ctx) = render_with(
        "<%= getwi('联动') %>",
        None,
        vec![entry_a, entry_b],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        json!({ "好感度": 150 }),
    );
    let _ = vars;
    assert_eq!(out, "图书馆很安静 与 150");
    // 未找到 → 空字符串
    let (out2, _) = render_with(
        "<%= getwi('不存在') %>",
        None,
        vec![entry("x", "y")],
        Vec::new(),
        Vec::new(),
        Vec::new(),
        json!({}),
    );
    assert_eq!(out2, "");
}

/// getchar 按字段名返回角色信息;未知字段/无角色 → ""
#[test]
fn getchar_returns_character_fields() {
    let c = CharacterCtx {
        name: "芽衣".into(),
        description: "兔族少女".into(),
        personality: "温柔".into(),
        scenario: "雪山".into(),
        avatar_url: Some("/av/1.png".into()),
        mes_example: "你好".into(),
        first_mes: "初次见面".into(),
    };
    let (out, _) = render_with(
        "<%= getchar('name') %>/<%= getchar('description') %>/<%= getchar('personality') %>/<%= getchar('scenario') %>/<%= getchar('avatar') %>/<%= getchar('first_mes') %>/<%= getchar('不存在') %>",
        Some(c),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        json!({}),
    );
    assert_eq!(out, "芽衣/兔族少女/温柔/雪山//av/1.png/初次见面/");
    // 无角色上下文 → 空
    let (out2, _) = render_with(
        "<%= getchar('name') %>",
        None,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        json!({}),
    );
    assert_eq!(out2, "");
}

/// getqr 按名称(+标签)查快速回复并嵌套渲染
#[test]
fn getqr_finds_quick_reply() {
    let qrs = vec![
        QuickReplyCtx {
            name: "战斗".into(),
            label: "开始".into(),
            content: "拔剑战斗,士气 <%= getvar('士气') %>".into(),
        },
        QuickReplyCtx {
            name: "战斗".into(),
            label: "撤退".into(),
            content: "果断撤退".into(),
        },
    ];
    let mut vars = AssistantVars::new();
    vars.set("士气", json!(88));
    let (out, _ctx) = render_with(
        "<%= getqr('战斗', '开始') %>|<%= getqr('战斗', '撤退') %>",
        None,
        Vec::new(),
        Vec::new(),
        qrs,
        Vec::new(),
        json!({ "士气": 88 }),
    );
    let _ = vars;
    assert_eq!(out, "拔剑战斗,士气 88|果断撤退");
    // 未找到 → 空
    let (out2, _) = render_with(
        "<%= getqr('不存在') %>",
        None,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        json!({}),
    );
    assert_eq!(out2, "");
}

/// getpreset 按名称查预设楼层并嵌套渲染
#[test]
fn getpreset_finds_preset_prompt() {
    let presets = vec![crate::parsing::assistant::PresetPromptCtx {
        name: "战斗风格".into(),
        content: "注重动作描写(<%= getvar('模式') %>)".into(),
    }];
    let mut vars = AssistantVars::new();
    vars.set("模式", json!("写实"));
    let (out, _ctx) = render_with(
        "<%= getpreset('战斗风格') %>",
        None,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        presets,
        json!({ "模式": "写实" }),
    );
    let _ = vars;
    assert_eq!(out, "注重动作描写(写实)");
}

/// getChatMessage 按索引/角色取消息(负数从尾数);getChatMessages 返回消息数组
#[test]
fn get_chat_message_and_messages() {
    let history = vec![
        message("user", "第一句"),
        message("assistant", "回复"),
        message("user", "最新"),
    ];
    let (out, _) = render_with(
        "<%= getChatMessage(0, 'user') %>|<%= getChatMessage(-1) %>|<%= getChatMessage(-2, 'assistant') %>",
        None,
        Vec::new(),
        history,
        Vec::new(),
        Vec::new(),
        json!({}),
    );
    assert_eq!(out, "第一句|最新|回复");
    // getChatMessages:取 role/content
    let (out2, _) = render_with(
        "<%= getChatMessages().length %>:<%= getChatMessages(0)[0].role %>:<%= getChatMessages()[2].content %>",
        None,
        Vec::new(),
        vec![
            message("user", "a"),
            message("assistant", "b"),
            message("user", "c"),
        ],
        Vec::new(),
        Vec::new(),
        json!({}),
    );
    assert_eq!(out2, "3:user:c");
    // 无历史 → 空 / 0
    let (out3, _) = render_with(
        "<%= getChatMessage(0) %>|<%= getChatMessages().length %>",
        None,
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        json!({}),
    );
    assert_eq!(out3, "|0");
}

/// matchChatMessages 按关键词(可选 role)检查历史;无历史 false
#[test]
fn match_chat_messages_checks_history() {
    let history = vec![message("user", "我在图书馆看书")];
    let (out, _) = render_with(
        "<% if (matchChatMessages(['图书馆'])) { %>命中<% } else { %>未命中<% } %>|<% if (matchChatMessages(['车站'])) { %>命中<% } else { %>未命中<% } %>",
        None,
        Vec::new(),
        history,
        Vec::new(),
        Vec::new(),
        json!({}),
    );
    assert_eq!(out, "命中|未命中");
    // role 过滤:仅匹配 user 消息
    let (out2, _) = render_with(
        "<% if (matchChatMessages(['图书馆'], 'assistant')) { %>命中<% } else { %>未命中<% } %>",
        None,
        Vec::new(),
        vec![message("user", "在图书馆")],
        Vec::new(),
        Vec::new(),
        json!({}),
    );
    assert_eq!(out2, "未命中");
}

/// injectPrompt 登记到上下文清单;getPromptsInjected/hasPromptsInjected 读取
#[test]
fn inject_prompt_registers_to_context() {
    let mut vars = AssistantVars::new();
    let mut ctx = crate::parsing::assistant::RenderCtx {
        vars: &mut vars,
        data: RenderCtxData::default(),
    };
    let out = crate::parsing::assistant::render_assistant_content_with(
        "<% injectPrompt('风格', '注重氛围描写', 10, true, 'u1'); %><%= hasPromptsInjected('风格') %>",
        &mut ctx,
    );
    assert_eq!(out, "true");
    assert_eq!(ctx.data.injected.len(), 1);
    assert_eq!(ctx.data.injected[0].key, "风格");
    assert_eq!(ctx.data.injected[0].order, 10);
    assert!(ctx.data.injected[0].sticky);
    assert_eq!(ctx.data.injected[0].uid, "u1");
    // getPromptsInjected 返回 JSON 数组
    let out2 = crate::parsing::assistant::render_assistant_content_with(
        "<%= getPromptsInjected() %>",
        &mut ctx,
    );
    assert!(
        out2.contains("风格") && out2.contains("注重氛围描写"),
        "out2: {out2}"
    );
}
