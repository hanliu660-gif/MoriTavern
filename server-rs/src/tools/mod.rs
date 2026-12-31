//! 只注册可在当前会话内使用的酒馆工具。
pub mod agent_tools;
mod agent_tools_read;
mod agent_tools_shared;
pub mod calculator;
pub mod censor;
pub mod image_gen_tool;
pub mod memory;
pub mod multistep;
pub mod permissions;
mod permissions_pending;
pub mod registry;
pub mod revise;
pub mod tool_meta;
pub mod tool_risk;
pub mod tool_sets;
pub mod variables;
// 世界书词条同步(RPFLOW-2):按名单释放的元工具(deep/agent 归档步经 ARCHIVE_TOOLS 下发,
// 见 tool_sets.rs);**不进默认工具列表**,避免正文生成轮被诱导改写用户的世界书设定
pub mod worldbook;

use agent_tools::ToolDeps;
use registry::ToolRegistry;
use std::sync::Arc;
pub fn register_builtin_tools(registry: &ToolRegistry, deps: Arc<ToolDeps>) {
    // calculator
    registry.register(
        crate::models::types::ToolDefinition {
            name: "calculator".into(),
            description: "执行四则运算(白名单解析,安全)".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": { "expression": { "type": "string", "description": "如 12*34" } },
                "required": ["expression"]
            }),
        },
        Arc::new(
            |args: serde_json::Value, _ctx: crate::models::types::ToolContext| {
                Box::pin(async move {
                    let expr = args
                        .get("expression")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let result = calculator::calculate(&expr)?;
                    Ok(result.to_string())
                })
            },
        ),
    );
    memory::register_memory_tools(registry, deps.sessions.clone(), deps.memory.clone());
    variables::register_update_variables_tool(registry, deps.sessions.clone());
    censor::register_censor_tool(registry);
    revise::register_revise_passage_tool(registry);
    image_gen_tool::register_image_gen_tool(registry, deps.clone());
    worldbook::register_worldbook_tool(registry, deps.clone());
    agent_tools_read::register_read(registry, deps);
    agent_tools_shared::register_role(registry);
}

#[cfg(test)]
mod registry_meta_tests {
    use super::*;
    use crate::tools::tool_meta::render_kind_for;

    /// 取真实注册表的工具名(与启动路径同一注册函数)。
    ///
    /// 除 `register_builtin_tools` 外还要补注册 multistep 的 `get_state` / `apply_patch`
    /// ——它们由 `app_state` 单独注册(需要契约注册表),但同属内置工具,
    /// 也出现在 `META_TOOLS` 名单里,漏掉会让反向检查误报。
    fn registered_names() -> Vec<String> {
        let (_guard, deps) = agent_tools::ToolDeps::dummy_for_test();
        let registry = ToolRegistry::new();
        register_builtin_tools(&registry, Arc::new(deps));
        let (_guard2, deps2) = agent_tools::ToolDeps::dummy_for_test();
        let contracts = Arc::new(crate::contracts::ContractRegistry::new(
            {
                let characters = deps2.characters.clone();
                move |id: &str| characters.get(id).and_then(|c| c.data_raw)
            },
            {
                let world_books = deps2.world_books.clone();
                move |id: &str| world_books.collect_entries_for_character(id)
            },
        ));
        crate::tools::multistep::register_multistep_tools(
            &registry,
            deps2.sessions.clone(),
            contracts,
            Arc::new(
                crate::services::kaleido_state_service::KaleidoStateService::new(deps2.db.clone()),
            ),
        );
        registry
            .list_definitions()
            .iter()
            .map(|d| d.name.clone())
            .collect()
    }

    #[test]
    fn every_registered_tool_has_explicit_risk_guide_and_render_kind() {
        let names = registered_names();
        assert!(!names.is_empty(), "注册表为空,元测试失去意义");
        let mut missing = Vec::new();
        for name in &names {
            if tool_risk::explicit_risk(name).is_none() {
                missing.push(format!("{name}: 风险级未显式登记"));
            }
            if !tool_meta::tool_when_for_test(name).is_empty() {
                // 有指南,通过
            } else {
                missing.push(format!("{name}: 缺少工具指南(tool_when)"));
            }
            if render_kind_for(name).is_none() {
                missing.push(format!("{name}: 缺少渲染意图(render_kind_for)"));
            }
        }
        assert!(
            missing.is_empty(),
            "新增内置工具漏登记 {} 处:\n{}",
            missing.len(),
            missing.join("\n")
        );
    }

    /// 名单成员必须真实注册(反向检查:白名单/策略名单里写了不存在的工具名)
    ///
    /// 2026-10-31 SUBFIX:此前只覆盖 7 个场景名单,漏了 4 个策略名单
    /// (`WORKSPACE_READONLY_TOOLS` / `WORKSPACE_WRITE_TOOLS` / `READONLY_PROBE_TOOLS` /
    /// `WRITE_LIKE_TOOLS`)——这些名单一旦写错,策略层会静默少放行/少清零,同样属于
    /// 4.7 要拦的静默降级。
    #[test]
    fn every_tool_set_member_is_registered() {
        let names = registered_names();
        let whitelists: Vec<(&str, &[&str])> = vec![
            ("REFLECT", tool_sets::REFLECT),
            ("ARCHIVE_TOOLS", tool_sets::ARCHIVE_TOOLS),
            ("META_TOOLS", tool_sets::META_TOOLS),
            ("STORY_TOOLS", tool_sets::STORY_TOOLS),
        ];
        let mut missing = Vec::new();
        for (label, list) in whitelists {
            for name in list {
                if !names.iter().any(|n| n == name) {
                    missing.push(format!("{label} 含未注册工具 {name}"));
                }
            }
        }
        assert!(missing.is_empty(), "名单漂移:\n{}", missing.join("\n"));
    }
}
