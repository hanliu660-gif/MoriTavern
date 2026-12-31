//! 聊天历史。完整保留消息顺序、原文和额外字段，阅读页可选择去掉重复的显示副本。
use crate::api::app_state::AppState;
use crate::api::{db_err, err_status};
use crate::models::types::MessageRecord;
use crate::parsing::macros::{expand_macros, needs_display_expansion, MacroCtx};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct HistoryQuery {
    session_id: Option<String>,
    #[serde(default)]
    compact: bool,
}

#[derive(Serialize)]
struct History<'a> {
    messages: Vec<DisplayMessage<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    count_snapshot: Option<String>,
}

#[derive(Serialize)]
struct DisplayMessage<'a> {
    #[serde(flatten)]
    message: &'a MessageRecord,
    #[serde(skip_serializing_if = "Option::is_none")]
    content_display: Option<Cow<'a, str>>,
}

impl<'a> DisplayMessage<'a> {
    fn plain(message: &'a MessageRecord, compact: bool) -> Self {
        Self {
            message,
            content_display: (!compact).then_some(Cow::Borrowed(&message.content)),
        }
    }
}

pub async fn history(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HistoryQuery>,
) -> Response {
    let Some(sid) = q.session_id.filter(|id| !id.trim().is_empty()) else {
        return err_status("缺少 session_id 查询参数", StatusCode::BAD_REQUEST);
    };
    // 查询、宏回放与一次性序列化均在阻塞线程执行。每个服务方法已在返回前释放读连接。
    let reader = Arc::clone(&state);
    match state
        .db_call(move || render(&reader, &sid, q.compact))
        .await
    {
        Ok(response) => response,
        Err(e) => db_err(&e),
    }
}

fn render(state: &AppState, sid: &str, compact: bool) -> Response {
    let Some(session) = state.sessions.get(sid) else {
        return err_status("会话不存在", StatusCode::NOT_FOUND);
    };
    let messages = state.sessions.get_messages(sid);
    let mut values: Vec<_> = messages
        .iter()
        .map(|m| DisplayMessage::plain(m, compact))
        .collect();
    // 显示层宏展开(只读):让宏在聊天气泡渲染时持续工作。
    // - 每条消息的宏上下文 history = 该条之前的消息({{lastMessage}} 显示「上一条」)
    // - vars 用持久化副本:{{setvar}}/{{addvar}} 仅影响本轮后续消息的显示,不写库
    //   (避免显示层重复回放 addvar 造成变量重复追加,污染生成状态)
    // - {{time}}/{{random}} 等随每次请求新鲜展开
    // 返回 content_display(展开后文本,渲染用)+ 保持 content 原文(编辑消息用,不污染存储)
    // 没有显示指令的会话无需读取整个角色卡或变量树。前缀投影只需覆盖最后一条宏之前的原文。
    if let Some(last) = messages
        .iter()
        .rposition(|m| needs_display_expansion(&m.content))
    {
        let character = state.characters.get(&session.character_id);
        let (name, description, personality, scenario, mes_example) = match &character {
            Some(c) => (
                c.chara_name.clone(),
                c.description.clone(),
                c.data_raw
                    .as_ref()
                    .and_then(|raw| raw.get("personality"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                c.data_raw
                    .as_ref()
                    .and_then(|raw| raw.get("scenario"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                c.data_raw
                    .as_ref()
                    .and_then(|raw| raw.get("mes_example"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
            ),
            None => (
                "角色".to_string(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ),
        };
        let mut vars = state.sessions.load_session_vars(sid);
        // 用户设定(USERPERSONA-1 / Phase 2 多面具):按角色解析 {{user}} / {{user_description}}
        let resolved_persona = state
            .user_persona
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get()
            .resolve_for_character(character.as_ref().map(|c| c.id.as_str()));
        let user_name = resolved_persona.user_name().unwrap_or("用户").to_string();
        let user_description = if resolved_persona.enabled {
            resolved_persona.description.clone()
        } else {
            String::new()
        };
        // 酒馆助手变量树副本:{{format_message_variable}}/{{getvar::stat_data.…}} 显示用
        let mut assistant_vars = state.sessions.load_assistant_vars(sid);
        // 7 作用域变量(计划二):chat 树/扁平层镜像同步,作用域宏族显示用
        let mut scopes = crate::parsing::scopes::ScopeVars::new();
        scopes.sync_chat_tree(&assistant_vars);
        scopes.sync_chat_flat(&vars);
        // ALGO-7：原始历史只投影一次，各条借用不含自身的前缀，避免累计 O(N²) 复制。
        // 必须保留原文而非 content_display，变量副本仍按原顺序连续回放。
        let display_history: Vec<(String, String)> = messages[..last]
            .iter()
            .map(|m| (m.role.clone(), m.content.clone()))
            .collect();
        let char_avatar = character
            .as_ref()
            .and_then(|c| c.avatar_path.as_deref())
            .unwrap_or("");
        for (i, m) in messages[..=last].iter().enumerate() {
            if !needs_display_expansion(&m.content) {
                continue;
            }
            let (last_swipe_id, current_swipe_id) =
                crate::parsing::macros::extract_swipe_ids_from_extra(&m.extra);
            let mut mctx = MacroCtx {
                character_name: &name,
                character_description: &description,
                user_name: &user_name,
                user_description: &user_description,
                user_input: "",
                personality: &personality,
                scenario: &scenario,
                mes_example: &mes_example,
                history: &display_history[..i],
                vars: &mut vars,
                assistant_vars: Some(&mut assistant_vars),
                scopes: Some(&mut scopes),
                user_avatar_path: "",
                char_avatar_path: char_avatar,
                last_swipe_id,
                current_swipe_id,
            };
            let display = expand_macros(&m.content, &mut mctx);
            // 宏结果可能是空字符串，只有与原文相同才允许省略。
            if display != m.content {
                values[i].content_display = Some(Cow::Owned(display));
            }
        }
    }
    // 长历史的计数仍在首屏响应后异步完成，省去网页再把同一份原文上传给本机服务。
    let count_snapshot = (compact && messages.len() >= 512).then(|| {
        crate::api::tokens::history_stamp(
            sid,
            messages
                .iter()
                .map(|m| (m.role.as_str(), m.content.as_str())),
        )
    });
    Json(History {
        messages: values,
        count_snapshot,
    })
    .into_response()
}
