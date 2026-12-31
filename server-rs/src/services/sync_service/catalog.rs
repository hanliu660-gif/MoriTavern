//! 数据与备份清单。配置文件白名单和客户端说明共用这一份登记。
#[derive(serde::Serialize)]
pub struct Rule {
    pub name: &'static str,
    pub scope: &'static str,
    pub archive: &'static str,
    pub note: &'static str,
    #[serde(skip)]
    files: &'static [&'static str],
}
pub const RULES: &[Rule] = &[
    Rule {
        name: "酒馆预设库、激活项及单卡绑定",
        scope: "便携配置",
        archive: "包含",
        note: "正文、使用中预设和单卡绑定",
        files: &[],
    },
    Rule {
        name: "当前提示词楼层与预设副本",
        scope: "便携配置",
        archive: "包含",
        note: "跟随激活的预设",
        files: &["prompt_floors.json"],
    },
    Rule {
        name: "温度、Top P、回复上限和上下文",
        scope: "便携配置",
        archive: "包含",
        note: "只传四项数字",
        files: &[],
    },
    Rule {
        name: "系统提示词、预设尾注和运行时提示词",
        scope: "仅本机",
        archive: "包含",
        note: "手写系统提示词和运行时文件留本机，预设内的文字随预设传输",
        files: &[],
    },
    Rule {
        name: "角色卡资料及原文件",
        scope: "角色卡与世界书",
        archive: "需齐全",
        note: "传角色数据，接收端重建 JSON。原始 PNG 请单独备份",
        files: &[],
    },
    Rule {
        name: "世界书、条目与启用开关",
        scope: "角色卡与世界书",
        archive: "包含",
        note: "含启用状态",
        files: &[],
    },
    Rule {
        name: "聊天、分支会话和消息正文",
        scope: "会话与用量",
        archive: "包含",
        note: "续写不同会保留分支",
        files: &[],
    },
    Rule {
        name: "分支关系、起点摘要和星标",
        scope: "会话与用量",
        archive: "包含",
        note: "同时勾选便携配置和会话",
        files: &["branch_meta.json"],
    },
    Rule {
        name: "群聊分组与角色游玩时长",
        scope: "便携配置",
        archive: "包含",
        note: "含群聊设置",
        files: &["group_chats.json", "character_playtime.json"],
    },
    Rule {
        name: "小手机朋友圈、秘密日记和小剧场",
        scope: "会话与用量",
        archive: "包含",
        note: "小手机设置另随便携配置",
        files: &["phone_sim_config.json"],
    },
    Rule {
        name: "角色文件区和会话文件",
        scope: "角色卡与世界书",
        archive: "目录内",
        note: "只同步角色文件区，会话外部附件需单独保存",
        files: &[],
    },
    Rule {
        name: "会话变量和助手变量树",
        scope: "会话与用量",
        archive: "包含",
        note: "",
        files: &[],
    },
    Rule {
        name: "全局、角色、预设、消息、脚本及扩展变量",
        scope: "按所属范围",
        archive: "包含",
        note: "按所属会话、角色或便携配置同步",
        files: &[],
    },
    Rule {
        name: "角色契约运行状态与变更历史",
        scope: "会话与用量",
        archive: "包含",
        note: "日志序号按本机重新分配",
        files: &[],
    },
    Rule {
        name: "长期记忆、置顶与选用状态",
        scope: "记忆与压缩",
        archive: "包含",
        note: "",
        files: &[],
    },
    Rule {
        name: "会话压缩摘要、修订和故事出处",
        scope: "记忆与压缩",
        archive: "包含",
        note: "摘要按消息位置还原，历史修订留本机",
        files: &[],
    },
    Rule {
        name: "结构化记忆表配置和压缩偏好",
        scope: "便携配置",
        archive: "包含",
        note: "结构化记忆表和压缩偏好随便携配置",
        files: &["memory_tables.json", "compaction_prefs.json"],
    },
    Rule {
        name: "累计用量和会话用量",
        scope: "会话与用量",
        archive: "包含",
        note: "",
        files: &[],
    },
    Rule {
        name: "作者注",
        scope: "便携配置",
        archive: "包含",
        note: "",
        files: &["author_notes.json"],
    },
    Rule {
        name: "面具、全局正则和路由保护",
        scope: "便携配置",
        archive: "包含",
        note: "",
        files: &[
            "user_persona.json",
            "regex_scripts.json",
            "route_guard.json",
        ],
    },
    Rule {
        name: "快速回复",
        scope: "便携配置",
        archive: "包含",
        note: "",
        files: &[],
    },
    Rule {
        name: "用户脚本及授权",
        scope: "便携配置",
        archive: "分开",
        note: "同步和整库备份均保留脚本内容，恢复后需重新授权",
        files: &[],
    },
    Rule {
        name: "角色头像和生图画廊",
        scope: "头像与画廊",
        archive: "目录内",
        note: "头像和画廊分开勾选",
        files: &[],
    },
    Rule {
        name: "酒馆插件、草稿和插件私有数据",
        scope: "仅本机",
        archive: "不含",
        note: "插件需在每台设备单独导入并授权",
        files: &[],
    },
    Rule {
        name: "连接、辅助模型、生图和语音设置",
        scope: "仅本机",
        archive: "分开",
        note: "同步不传连接设置。整库备份包含设置，不含设备主密钥，换机可能需要重新填写",
        files: &[],
    },
    Rule {
        name: "主题、字号、置顶角色和阅读界面",
        scope: "仅本机",
        archive: "不含",
        note: "浏览器本地偏好",
        files: &[],
    },
    Rule {
        name: "上次会话位置和未发送草稿",
        scope: "仅本机",
        archive: "不含",
        note: "浏览器本地状态",
        files: &[],
    },
    Rule {
        name: "前端卡的本地存档和资源缓存",
        scope: "仅本机",
        archive: "不含",
        note: "浏览器本地数据",
        files: &[],
    },
    Rule {
        name: "日志、旧备份和自动备份历史",
        scope: "仅本机",
        archive: "不含",
        note: "请单独保存需要的备份",
        files: &[],
    },
];
pub fn configs() -> impl Iterator<Item = &'static str> {
    RULES.iter().flat_map(|rule| rule.files.iter().copied())
}

#[test]
fn inventory_has_one_owner_per_file_and_excludes_device_settings() {
    use std::collections::HashSet;
    assert_eq!(RULES.len(), 29);
    assert_eq!(
        RULES.iter().map(|r| r.name).collect::<HashSet<_>>().len(),
        29
    );
    let files: HashSet<_> = configs().collect();
    assert_eq!(files.len(), configs().count());
    assert_eq!(files.len(), 11);
    for name in [
        "settings.json",
        "sync.json",
        "AGENTS_RUNTIME.md",
        "script_authorizations.json",
        "agent_flows.json",
        "task_executors.json",
        "tool_permissions.json",
        "mori-extensions-v1/plugin.json",
    ] {
        assert!(!files.contains(name));
    }
    assert!(RULES
        .iter()
        .all(|r| !r.scope.is_empty() && !r.archive.is_empty()));
}
