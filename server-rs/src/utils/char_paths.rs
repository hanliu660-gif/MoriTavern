// 角色文件区相对路径安全校验与会话隔离映射（L1 纯函数，零上层依赖）。
// 原位于 tools/agent_tools_shared.rs，下沉至 L1 utils 以斩断 services/undo_service -> tools 双向依赖。

/// 相对路径安全校验:规范化(反斜杠转正斜杠、去空段),拒绝绝对路径/盘符/上级目录/空
pub fn safe_rel_path(p: &str) -> Result<String, String> {
    // 绝对路径(Unix 前缀 /、Windows 盘符 C: 或 UNC \\)直接拒绝,防止逃离角色文件区
    if p.starts_with('/') || p.starts_with('\\') || p.contains(':') {
        return Err(format!("非法路径(不允许绝对路径/盘符): {p}"));
    }
    let norm = p.replace('\\', "/");
    let mut segs = Vec::new();
    for seg in norm.split('/') {
        match seg.trim() {
            "" | "." => continue,
            ".." => return Err(format!("非法路径(不允许上级目录): {p}")),
            s => segs.push(s),
        }
    }
    if segs.is_empty() {
        return Err("路径不能为空".into());
    }
    Ok(segs.join("/"))
}

/// 需要按会话自动隔离的角色剧情档案(避免同一角色的平行会话互相覆写大纲与人物关系)。
const SESSION_SCOPED_ARCHIVE_FILES: [&str; 2] = ["大纲.md", "人物关系.md"];

/// 解析角色文件区相对路径:先做 safe_rel_path 校验,对 `大纲.md` / `人物关系.md`
/// 在聊天会话中自动映射到 `sessions/{session_id}/{name}`,确保跨会话完全隔离。
pub fn resolve_character_file_rel(session_id: &str, rel: &str) -> Result<String, String> {
    let norm = safe_rel_path(rel)?;
    if SESSION_SCOPED_ARCHIVE_FILES.contains(&norm.as_str())
        && !session_id.trim().is_empty()
        && !session_id.starts_with("task:")
    {
        let safe_sid: String = session_id
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if !safe_sid.is_empty() {
            return Ok(format!("sessions/{safe_sid}/{norm}"));
        }
    }
    Ok(norm)
}
