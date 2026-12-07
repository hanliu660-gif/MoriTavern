// 后端插件:自定义工具加载器
// 约定:data/plugins/tools/*.json 定义工具,格式:
// {
//   "name": "weather",                    // 工具名(唯一)
//   "description": "查询天气",
//   "parameters": { "type": "object", ... },   // JSON Schema(OpenAI 兼容)
//   "script": "city = args.city\nresult = city ? \"查询 \" + city + \" 的天气\" : \"缺少 city 参数\"",
// }
// script 执行器为受控指令求值(2026-10-07 求值器升级):语句序列(中间变量)+ 多级成员链 +
// 下标 [n] + 算术与字符串拼接 + 白名单函数,不使用 eval。**语法形态错误在加载期**由
// `validate_script` 拦截(不再等模型调用才失败);求值期错误(未知成员/越界/类型不符)
// 显式报错回传,不再静默返回空(唯一例外:args 直接属性缺失 → 空串,兼容既有写法)。
//
// ## 代际边界(L3 青层·活;2026-09-14 依赖倒置)
//
// 本模块是**纯解析器 + 白名单求值器**:它把 JSON 文件解析成工具定义、把脚本求值成字符串,
// **不持有工具注册表**。注册动作由宿主(组合根 `api/app_state.rs` / `api/plugins.rs`)完成。
//
// 为什么这样切分(三结合「隔离」判据):L3 不得依赖 L2,而工具注册表是 L2 骨干设施。
// 若本模块直接 `registry.register_external(...)`,就构成 `L3→L2` 越代依赖。
// 倒置后本模块只依赖 L1(`models::types::ToolDefinition`),注册由组合根装配
// ——这正是「青层能力经显式接缝注入」的标准形态(参照 `task_core::TaskBackend` 先例)。
use crate::models::types::ToolDefinition;
use serde_json::Value;
mod script_eval;
mod script_validate;
#[cfg(test)]
#[path = "plugins_tests.rs"]
mod tests;

use script_eval::eval_tool_script;
pub use script_validate::validate_script;
use std::path::{Path, PathBuf};

/// 工具插件定义(从 JSON 文件加载)
#[derive(Debug, Clone, serde::Deserialize)]
pub struct ToolPluginConfig {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub parameters: Value,
    #[serde(default)]
    pub script: String,
    /// 虚拟文件夹路径(IMPHUB「附件管理」;空 = 未分组)。**仅元数据**:
    /// 加载器不消费它(注册语义只看 name/script),移动分组 = 原地改写文件里的这个字段;
    /// 旧插件文件缺该键 → 空串(零迁移)。
    #[serde(default)]
    pub folder: String,
}

/// 已解析待注册的工具插件。
///
/// 宿主拿到它之后自行调用注册表登记(执行器由 [`plugin_executor`] 构造);
/// 本模块不参与注册,故不依赖任何 L2 设施。
#[derive(Debug, Clone)]
pub struct LoadedToolPlugin {
    /// 可直接交给工具注册表的定义(name/description/parameters)
    pub definition: ToolDefinition,
    /// 原始脚本正文(交给 [`plugin_executor`] 构造执行器)
    pub script: String,
    /// 来源文件基名(供 UI「按文件分组」展示与错误定位;非完整路径)
    pub file: String,
    /// 虚拟文件夹路径(IMPHUB「附件管理」;空 = 未分组;仅供管理面展示/移动)
    pub folder: String,
}

/// 校验并解析一份工具插件 JSON 正文(**不落盘、不注册**)。
///
/// 校验规则与 `parse_file` **同一套**(单一出处,`parse_file` 也走本函数):name/script 非空
/// 之外,还有名称格式与脚本语法两道加载期闸门。批量导入(`POST /api/plugins/tools/import`)
/// 在**写入前**逐项调它把关——写了坏文件再回滚会污染插件目录,也会覆盖掉同名旧文件。
pub fn parse_plugin_json(raw: &str) -> Result<ToolPluginConfig, String> {
    let cfg: ToolPluginConfig =
        serde_json::from_str(raw).map_err(|e| format!("JSON 解析失败: {e}"))?;
    if cfg.name.trim().is_empty() {
        return Err("name 不能为空".into());
    }
    if cfg.script.trim().is_empty() {
        return Err("script 不能为空".into());
    }
    // 名称格式校验（2026-09-14 安全加固，见 known-limitations L19）：
    // ① 只允许小写字母/数字/下划线，且首字符为字母——防注入怪异字符与不可见字符；
    // ② **不得占用保留前缀** `mcp_`（MCP 工具命名空间）与 `agent` 系内置域，
    //    否则插件可在授权裁决的「未知外部工具」语义上伪装成已知工具族。
    //    跨命名空间的名称伪造比单纯重名更隐蔽（重名由 register_plugins 拦），
    //    故在解析期就拒绝。
    validate_plugin_name(&cfg.name)?;
    // 加载期脚本语法校验(PLGM 1.2):语法形态错误在这里就报,不再等模型调用才失败
    validate_script(&cfg.script)?;
    Ok(cfg)
}

pub struct ToolPluginLoader {
    dir: PathBuf,
}

impl ToolPluginLoader {
    pub fn new(dir: PathBuf) -> Self {
        ToolPluginLoader { dir }
    }

    /// 解析目录下全部工具插件(**不注册**);返回 (已解析列表, 失败列表)
    ///
    /// 宿主负责把返回的定义逐条注册进工具注册表——注册是 L2 装配动作,不属 L3 加载器职责。
    pub fn parse_all(&self) -> (Vec<LoadedToolPlugin>, Vec<String>) {
        let mut loaded = Vec::new();
        let mut errors = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return (loaded, errors);
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().map(|e| e == "json").unwrap_or(false))
            .collect();
        files.sort();
        for file in files {
            match self.parse_file(&file) {
                Ok(plugin) => loaded.push(plugin),
                Err(e) => errors.push(format!(
                    "{}: {e}",
                    file.file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default()
                )),
            }
        }
        (loaded, errors)
    }

    /// 解析单个工具插件文件(**不注册**;供导入 API 复用)
    pub fn parse_file(&self, file: &Path) -> Result<LoadedToolPlugin, String> {
        let raw = std::fs::read_to_string(file).map_err(|e| format!("读取失败: {e}"))?;
        let cfg = parse_plugin_json(&raw)?;
        Ok(LoadedToolPlugin {
            definition: ToolDefinition {
                name: cfg.name,
                description: cfg.description,
                parameters: cfg.parameters,
            },
            script: cfg.script,
            folder: cfg.folder,
            file: file
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default(),
        })
    }

    /// 列出已加载工具插件文件(供 API 展示)
    pub fn list_files(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".json"))
            .collect();
        names.sort();
        names
    }
}

/// 把已解析的插件构造成可直接注册的执行器（**纯构造，无 L2 依赖**）。
///
/// 宿主拿到返回值后自行调 `registrar.register_external(def, exec, None, ToolOrigin::Plugin)`。
/// 之所以把「构造」与「注册」分开，是为了让本模块（L3）不依赖工具注册表（L2）——
/// 这正是依赖倒置的落点。
pub fn plugin_executor(script: &str) -> crate::models::types::ToolExecutor {
    let script = script.to_string();
    std::sync::Arc::new(
        move |args: Value, _ctx| -> futures::future::BoxFuture<'static, Result<String, String>> {
            let script = script.clone();
            Box::pin(async move { eval_tool_script(&script, args) })
        },
    )
}

/// 插件工具名格式校验(2026-09-14;安全加固,见 `docs/遗留.md` L19)。
///
/// 规则:
/// - 非空、`^[a-z][a-z0-9_]*$`、长度 ≤ 48;
/// - 不得以保留前缀开头:`mcp_`(MCP 命名空间)、`agent`(内置 agent 工具域)。
///
/// 拒绝的理由不是「不好看」,而是**命名空间伪造**:授权裁决按工具名判定风险与来源,
/// 一个叫 `mcp_fs_read` 的插件会被误认为 MCP 工具。跨命名空间的伪造比重名更隐蔽,
/// 故在解析期即拒(重名另有 `register_plugins` 的内置名校验兜底)。
fn validate_plugin_name(name: &str) -> Result<(), String> {
    const MAX_LEN: usize = 48;
    const RESERVED_PREFIXES: &[&str] = &["mcp_", "agent"];
    if name.len() > MAX_LEN {
        return Err(format!("name 过长({} > {MAX_LEN})", name.len()));
    }
    let mut chars = name.chars();
    let first = chars.next().ok_or("name 不能为空")?;
    if !first.is_ascii_lowercase() {
        return Err("name 首字符须为小写字母".into());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        return Err("name 只允许小写字母/数字/下划线".into());
    }
    for p in RESERVED_PREFIXES {
        if name.starts_with(p) {
            return Err(format!("name 不得使用保留前缀 `{p}`(防命名空间伪造)"));
        }
    }
    Ok(())
}

