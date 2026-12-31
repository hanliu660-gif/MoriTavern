// 会话级 MVU 生命周期闭环(L2 中层 · services/session_mvu):
// 从 session_service.rs 拆出(遵守千行上限),负责两处状态闭环:
//   1. 开场白 MVU 初始化(create_session / regreet / ensure_session):
//      若首条开场白含 `<initvar>` 或 `<UpdateVariable>`/`<VariableUpdate>`/`<Update>`,
//      应用到 `session_assistant_vars` 并落库首楼 `extra.mvu`,确保首轮提示词装配立即可见。
//   2. 编辑 assistant 消息重算(PUT /api/chat/messages/{id} 与 PUT /api/sessions/{id}/messages/{mid}):
//      当编辑后的 assistant 正文含 `<UpdateVariable>`/`<Update>`(或首楼含 `<initvar>`),
//      基于前序 assistant 消息快照(或角色 `[InitVar]`)重算并写回 `extra.mvu` 与 `session_assistant_vars`。
// 注意(check-arch 规则 E):services 生产代码严禁 `.expect(`。
use crate::models::types::MessageRecord;
use crate::parsing::assistant::{
    clean_mvu_metadata, collect_init_vars, compute_delta_data, extract_initvar_blocks, merge_deep,
    merge_init_vars_existing_wins, parse_init_var_content, parse_update_variable, AssistantVars,
};
use crate::parsing::world_book::{character_book_entries, WorldEntry};
use crate::services::character_service::CharacterService;
use crate::services::session_service::SessionService;
use crate::services::world_book_service::WorldBookService;
use serde_json::{json, Map, Value};

/// 收集角色卡内嵌 `character_book` 与独立绑定世界书条目,返回 `(角色卡内嵌, 独立世界书)`。
fn collect_character_world_entries(
    characters: &CharacterService,
    world_books: Option<&WorldBookService>,
    character_id: &str,
) -> (Vec<WorldEntry>, Vec<WorldEntry>) {
    let char_entries = characters
        .get(character_id)
        .and_then(|rec| rec.data_raw)
        .map(|raw| character_book_entries(&raw))
        .unwrap_or_default();
    let ext_entries = world_books
        .map(|wb| wb.collect_entries_for_character(character_id))
        .unwrap_or_default();
    (char_entries, ext_entries)
}

/// 合并角色卡内嵌与独立世界书的 `[InitVar]` 初始变量树。
fn build_character_init_vars(
    characters: &CharacterService,
    world_books: Option<&WorldBookService>,
    character_id: &str,
) -> AssistantVars {
    let (mut all_entries, ext_entries) =
        collect_character_world_entries(characters, world_books, character_id);
    all_entries.extend(ext_entries);
    collect_init_vars(&all_entries)
}

/// 按 MagVarUpdate 约定解析开场白内 `<initvar>` 块:
/// 以 `<initvar>` 块为基准(覆盖角色卡内嵌 `[InitVar]`),并保留独立世界书不冲突顶层键。
fn build_greeting_override_vars(
    initvar_blocks: &[String],
    characters: &CharacterService,
    world_books: Option<&WorldBookService>,
    character_id: &str,
) -> AssistantVars {
    let mut greeting_tree = json!({});
    let mut parsed_any = false;
    for block in initvar_blocks {
        if let Some(val) = parse_init_var_content(block) {
            merge_deep(&mut greeting_tree, &val);
            parsed_any = true;
        }
    }
    clean_mvu_metadata(&mut greeting_tree);
    if !parsed_any || greeting_tree.as_object().is_none_or(|m| m.is_empty()) {
        return build_character_init_vars(characters, world_books, character_id);
    }
    let ext_entries = world_books
        .map(|wb| wb.collect_entries_for_character(character_id))
        .unwrap_or_default();
    let ext_init = collect_init_vars(&ext_entries);
    let merged = merge_init_vars_existing_wins(&greeting_tree, ext_init.tree());
    AssistantVars::from_value(merged)
}

/// 构造持久化到 `extra.mvu` 的快照对象(保留原有附加字段,更新 `stat_data` 与非空 `delta_data`)。
fn build_mvu_snapshot(
    existing_mvu: Option<&Map<String, Value>>,
    stat_data: Value,
    delta_data: Value,
) -> Value {
    let mut obj = existing_mvu.cloned().unwrap_or_default();
    obj.insert("stat_data".into(), stat_data);
    if delta_data.as_object().is_some_and(|m| !m.is_empty()) {
        obj.insert("delta_data".into(), delta_data);
    } else {
        obj.remove("delta_data");
    }
    Value::Object(obj)
}

/// 新建会话 / `regreet` 播种开场白(message 0)后执行开场白 MVU 初始化:
/// - 仅当开场白含 `<initvar>` 或 `<UpdateVariable>`/`<VariableUpdate>`/`<Update>` 补丁时生效
///   (普通开场白零副作用,保持既有会话与 regreet 契约);
/// - 将初始与补丁结果落库到 `session_assistant_vars` 及开场白消息 `extra.mvu`。
pub fn init_greeting_mvu(
    sessions: &SessionService,
    characters: &CharacterService,
    world_books: Option<&WorldBookService>,
    session_id: &str,
    character_id: &str,
    greeting_msg_id: i64,
    greeting_content: &str,
) -> bool {
    let Some((vars, snapshot)) = prepare_greeting_mvu(
        characters,
        world_books,
        session_id,
        character_id,
        greeting_content,
    ) else {
        return false;
    };
    if let Err(e) = sessions.save_assistant_vars(session_id, &vars) {
        tracing::warn!(session_id, error = e, "开场白 MVU 变量树落库失败");
    }
    let _ = sessions.merge_message_extra(session_id, greeting_msg_id, json!({ "mvu": snapshot }));
    true
}

/// 先准备变量和展示快照。换开场时，两者必须随开场正文一起提交。
pub(crate) fn prepare_greeting_mvu(
    characters: &CharacterService,
    world_books: Option<&WorldBookService>,
    session_id: &str,
    character_id: &str,
    greeting_content: &str,
) -> Option<(AssistantVars, Value)> {
    let initvar_blocks = extract_initvar_blocks(greeting_content);
    let (_clean, patch_ops) = parse_update_variable(greeting_content);
    if initvar_blocks.is_empty() && patch_ops.is_empty() {
        return None;
    }

    let mut vars = if !initvar_blocks.is_empty() {
        build_greeting_override_vars(&initvar_blocks, characters, world_books, character_id)
    } else {
        build_character_init_vars(characters, world_books, character_id)
    };

    let before_tree = vars.tree().clone();
    if !patch_ops.is_empty() {
        let (applied, warnings) = vars.apply_patches_lenient(&patch_ops);
        if !warnings.is_empty() {
            tracing::warn!(
                session_id = session_id,
                applied = applied,
                skipped = warnings.len(),
                detail = warnings.join("; "),
                "开场白 MVU 补丁存在部分无效条目,已跳过"
            );
        }
    }

    if vars.is_empty() {
        return None;
    }

    let after_tree = vars.tree().clone();
    let delta_data = compute_delta_data(&before_tree, &after_tree);
    Some((vars, build_mvu_snapshot(None, after_tree, delta_data)))
}

/// 编辑 assistant 消息后重算 MVU 快照与会话级 `session_assistant_vars`:
/// - 仅当 `edited_msg` 为 `assistant` 且编辑后的内容含 `<UpdateVariable>`/`<VariableUpdate>`/`<Update>`
///   (或首楼开场白含 `<initvar>`)时重算;纯正文编辑原样保留既有 `extra.mvu` 与 swipe 快照;
/// - 基线取 `id < edited_msg.id` 中最近一条含 `extra.mvu.stat_data` 的 assistant 消息快照,
///   无前序快照时回退角色 `[InitVar]` 初始变量;
/// - 写回该消息 `extra.mvu`(及当前激活 swipe 的 `mvu`),并刷新 `session_assistant_vars`。
pub fn reparse_edited_assistant_mvu(
    sessions: &SessionService,
    characters: &CharacterService,
    world_books: Option<&WorldBookService>,
    session_id: &str,
    edited_msg: &MessageRecord,
) -> Option<MessageRecord> {
    if edited_msg.role != "assistant" {
        return None;
    }

    let all_msgs = sessions.get_messages(session_id);
    let is_first_msg = edited_msg.extra.get("first_mes").and_then(|v| v.as_bool()) == Some(true)
        || all_msgs.first().map(|m| m.id) == Some(edited_msg.id);

    let initvar_blocks = if is_first_msg {
        extract_initvar_blocks(&edited_msg.content)
    } else {
        Vec::new()
    };
    let (_clean, patch_ops) = parse_update_variable(&edited_msg.content);
    if initvar_blocks.is_empty() && patch_ops.is_empty() {
        return None;
    }

    let prior_stat = all_msgs
        .iter()
        .rev()
        .filter(|m| m.role == "assistant" && m.id < edited_msg.id)
        .find_map(|m| {
            m.extra
                .get("mvu")
                .and_then(|v| v.get("stat_data"))
                .filter(|v| !v.is_null())
                .cloned()
        });

    let character_id = sessions
        .get(session_id)
        .map(|s| s.character_id)
        .unwrap_or_default();

    let mut vars = if !initvar_blocks.is_empty() {
        build_greeting_override_vars(&initvar_blocks, characters, world_books, &character_id)
    } else if let Some(sd) = prior_stat {
        AssistantVars::from_value(sd)
    } else if !character_id.is_empty() {
        build_character_init_vars(characters, world_books, &character_id)
    } else {
        AssistantVars::new()
    };

    let before_tree = vars.tree().clone();
    if !patch_ops.is_empty() {
        let (applied, warnings) = vars.apply_patches_lenient(&patch_ops);
        if !warnings.is_empty() {
            tracing::warn!(
                session_id = session_id,
                message_id = edited_msg.id,
                applied = applied,
                skipped = warnings.len(),
                detail = warnings.join("; "),
                "编辑消息重算 MVU 补丁存在部分无效条目,已跳过"
            );
        }
    }

    let after_tree = vars.tree().clone();
    let delta_data = compute_delta_data(&before_tree, &after_tree);

    let mut extra = edited_msg.extra.as_object().cloned().unwrap_or_default();
    let existing_mvu = extra.get("mvu").and_then(|v| v.as_object());
    let mvu_val = build_mvu_snapshot(existing_mvu, after_tree, delta_data);
    extra.insert("mvu".into(), mvu_val.clone());

    let active_swipe = extra
        .get("swipe_id")
        .and_then(|v| v.as_u64())
        .map(|v| v as usize);
    if let Some(swipes) = extra.get_mut("swipes").and_then(|v| v.as_array_mut()) {
        if !swipes.is_empty() {
            let idx = active_swipe
                .unwrap_or(swipes.len() - 1)
                .min(swipes.len() - 1);
            if let Some(entry) = swipes.get_mut(idx).and_then(|v| v.as_object_mut()) {
                entry.insert("mvu".into(), mvu_val);
            }
        }
    }

    let updated = sessions.update_message_full(
        session_id,
        edited_msg.id,
        &edited_msg.content,
        Value::Object(extra),
    );
    let _ = sessions.recalculate_assistant_vars(session_id, None);
    updated
}
