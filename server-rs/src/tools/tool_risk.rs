use crate::models::tool_policy::ToolRisk;

pub(crate) fn explicit_risk(tool: &str) -> Option<ToolRisk> {
    match tool {
        "calculator" | "memory_read" | "read" | "role" | "censor_text" | "get_state"
        | "revise_passage" => Some(ToolRisk::Safe),
        "generate_image" => Some(ToolRisk::Sensitive),
        "memory_write" | "update_variables" | "apply_patch" | "worldbook_update" => {
            Some(ToolRisk::Dangerous)
        }
        _ => None,
    }
}

pub(crate) fn default_risk(tool: &str) -> ToolRisk {
    explicit_risk(tool).unwrap_or(ToolRisk::Dangerous)
}
