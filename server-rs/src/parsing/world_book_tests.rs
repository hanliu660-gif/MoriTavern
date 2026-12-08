use super::*;
use serde_json::json;

/// 测试用条目视图:只关心 id/comment/content,其余取缺省值
fn test_view(
    id: i64,
    comment: &str,
    content: &str,
) -> crate::models::types::WorldBookEntryView {
    crate::models::types::WorldBookEntryView {
        id,
        comment: comment.into(),
        keys: vec![comment.into()],
        keys_secondary: vec![],
        regex: None,
        use_regex: false,
        constant: false,
        enabled: true,
        content: content.into(),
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
    }
}

/// 独立世界书 ST 导出格式(对象 entries + originalData)
#[test]
fn parses_st_object_entries_format() {
    let raw = json!({
        "entries": {
            "0": { "uid": 0, "comment": "地点", "keys": ["图书馆"], "content": "图书馆安静。", "constant": false, "disable": false, "position": 0 },
            "1": { "uid": 1, "comment": "人物", "keys": ["芽衣"], "content": "芽衣是兔族少女。", "constant": true, "disable": false, "position": 0 }
        },
        "originalData": { "entries": [] }
    });
    let entries = collect_entries(&raw);
    assert_eq!(entries.len(), 2);
    let mei = entries.iter().find(|e| e.comment == "人物").unwrap();
    assert!(mei.constant);
    assert!(mei.enabled);
    assert_eq!(mei.keys, vec!["芽衣"]);
    let loc = entries.iter().find(|e| e.comment == "地点").unwrap();
    assert_eq!(loc.id, 0);
    assert!(!loc.constant);
}

/// 独立世界书数组 entries 格式
#[test]
fn parses_st_array_entries_format() {
    let raw = json!({
        "entries": [
            { "uid": 3, "comment": "A", "keys": ["a"], "content": "内容A", "constant": false, "position": 0 },
            { "uid": 1, "comment": "B", "keys": [], "content": "内容B", "constant": true, "position": 0 }
        ]
    });
    let entries = collect_entries(&raw);
    assert_eq!(entries.len(), 2);
    // 按 id 稳定排序:A(3) 在 B(1) 之后
    assert_eq!(entries[0].comment, "B");
    assert_eq!(entries[1].comment, "A");
}

/// 角色卡 character_book.entries(snake_case:enabled/id/key)
#[test]
fn parses_character_book_entries() {
    let raw = json!({
        "character_book": {
            "name": "小兔子",
            "entries": [
                { "id": 0, "comment": "[InitVar]", "content": "世界:\n 时间: 14:30", "enabled": false, "constant": false },
                { "id": 1, "comment": "分阶段人设", "keys": [], "content": "<emily_staged_performance>…", "enabled": true, "constant": true }
            ]
        }
    });
    let entries = character_book_entries(&raw);
    assert_eq!(entries.len(), 2);
    assert!(!entries[0].enabled);
    assert!(entries[1].enabled);
    assert!(entries[1].constant);
}

/// 角色卡 V3 布局:character_book 位于 data 子对象内
#[test]
fn parses_character_book_v3_layout() {
    let raw = json!({
        "spec": "chara_card_v3",
        "data": {
            "character_book": {
                "name": "小兔子",
                "entries": [
                    { "id": 0, "comment": "世界观", "content": "兽人社会。", "enabled": true, "constant": true }
                ]
            }
        }
    });
    let entries = character_book_entries(&raw);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].comment, "世界观");
    assert!(entries[0].constant);
}

/// 单条对象也可识别
#[test]
fn parses_single_entry_object() {
    let raw = json!({ "uid": 9, "comment": "世界观", "keys": ["兽人"], "content": "兽人社会。", "constant": false });
    let entries = collect_entries(&raw);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].content, "兽人社会。");
}

/// key 字段为字符串时归一为数组
#[test]
fn keys_accepts_single_string() {
    let raw = json!({ "uid": 1, "key": "火车站", "content": "车站", "constant": false });
    let entries = collect_entries(&raw);
    assert_eq!(entries[0].keys, vec!["火车站"]);
}

/// regex + use_regex 解析(兼容 useRegex camelCase)
#[test]
fn parses_regex_field() {
    let raw = json!({ "entries": [
        { "uid": 0, "comment": "正则条目", "regex": "\\d{4}-\\d{2}", "use_regex": true, "content": "匹配日期", "constant": false, "disable": false },
        { "uid": 1, "comment": "camel", "regex": "abc", "useRegex": true, "content": "camel 条目", "constant": false },
        { "uid": 2, "comment": "未启用正则", "regex": "xyz", "use_regex": false, "content": "走 keys", "constant": false },
        { "uid": 3, "comment": "只有正则", "regex": "solo", "use_regex": true, "content": "", "constant": false }
    ] });
    let entries = collect_entries(&raw);
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[0].regex.as_deref(), Some("\\d{4}-\\d{2}"));
    assert!(entries[0].use_regex);
    assert!(entries[1].use_regex);
    assert!(!entries[2].use_regex);
    // 只有正则无 content 的条目仍保留(有效)
    assert_eq!(entries[3].regex.as_deref(), Some("solo"));
    // 空 content + 无 keys + 无 regex 仍被过滤
    let empty =
        json!({ "uid": 9, "comment": "空", "content": "", "keys": [], "constant": false });
    assert!(collect_entries(&empty).is_empty());
}

/// 无效条目(无 content 无 keys)被过滤
#[test]
fn filters_invalid_entries() {
    let raw = json!({ "entries": [
        { "uid": 0, "comment": "empty", "content": "", "keys": [], "constant": false },
        { "uid": 1, "comment": "ok", "content": "有效", "keys": ["k"], "constant": false }
    ] });
    let entries = collect_entries(&raw);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].comment, "ok");
}

/// 文件解析:名称回退到文件名
#[test]
fn parses_file_with_name_fallback() {
    let raw = br#"{"entries":{"0":{"uid":0,"keys":["a"],"content":"x","constant":true,"disable":false}}}"#;
    let parsed = parse_world_book_file(raw, "我的世界书.json").unwrap();
    assert_eq!(parsed.name, "我的世界书");
    assert_eq!(parsed.entries.len(), 1);
    // data_raw 无损保留
    assert!(parsed.data_raw.get("entries").is_some());
}

/// 非 JSON / 空条目 → 报错
#[test]
fn rejects_invalid_files() {
    assert!(parse_world_book_file(b"not json", "a.json").is_err());
    assert!(parse_world_book_file(br#"{"entries":{}}"#, "a.json").is_err());
}

/// ST originalData 导出:position 为字符串(before_char 等)、insertion_order、secondary_keys
#[test]
fn parses_st_original_data_layout() {
    let raw = json!({
        "entries": [
            { "comment": "主线", "keys": [], "constant": true, "content": "主线设定。", "position": "before_char", "insertion_order": 100, "secondary_keys": ["副1", "副2"], "case_sensitive": null, "use_regex": true }
        ]
    });
    let entries = collect_entries(&raw);
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e.position, 0, "before_char → 0");
    assert_eq!(e.order, 100, "insertion_order → order");
    assert_eq!(
        e.keys_secondary,
        vec!["副1", "副2"],
        "secondary_keys → 副关键词"
    );
    // 大小写敏感 null → false
    assert!(!e.case_sensitive);
    // use_regex=true 无独立 regex 字段 → 保留声明值,命中阶段 keys 按 ST 语义当正则
    assert!(e.use_regex);
}

/// ST 语义:use_regex=true 且无独立 regex 字段时,keys 作为正则模式匹配
/// (吸血鬼板板鸭卡:全条目 use_regex=true + keys=["system log"] 触发格式规范注入)
#[test]
fn keys_act_as_regex_when_use_regex_without_regex_field() {
    let raw = json!({
        "entries": [
            { "comment": "格式规范", "keys": ["system log"], "use_regex": true, "content": "<response_format_guidance>输出 JSON</response_format_guidance>", "constant": false }
        ]
    });
    let entries = collect_entries(&raw);
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert!(e.use_regex);
    assert!(e.regex.is_none());
    // keys 按正则命中(大小写不敏感:缺省 case_sensitive=false)
    assert!(entry_matches_texts(
        e,
        &["/* system log(IGNORE the line): continue */".to_string()]
    ));
    assert!(entry_matches_texts(
        e,
        &["前缀 SYSTEM LOG 后缀".to_string()]
    ));
    assert!(!entry_matches_texts(e, &["普通对话没有触发词".to_string()]));
    // 正则语法生效(通配符)
    let raw2 = json!({
        "entries": [
            { "comment": "正则键", "keys": ["sys(tem)?\\s+log"], "use_regex": true, "content": "x", "constant": false }
        ]
    });
    let e2 = &collect_entries(&raw2)[0];
    assert!(entry_matches_texts(e2, &["system  log".to_string()]));
    assert!(entry_matches_texts(e2, &["sys log".to_string()]));
    // 无效正则模式:该模式跳过,不拖垮其他模式
    let raw3 = json!({
        "entries": [
            { "comment": "混合", "keys": ["([", "hit-me"], "use_regex": true, "content": "x", "constant": false }
        ]
    });
    let e3 = &collect_entries(&raw3)[0];
    assert!(entry_matches_texts(e3, &["hit-me".to_string()]));
}

/// 正则编译缓存(2026-09-14):同模式重复匹配结果稳定一致,
/// 且大小写敏感与不敏感是两个独立缓存键(不得互相污染)。
#[test]
fn regex_cache_preserves_semantics_across_repeats() {
    let mut insensitive = WorldEntry {
        id: 1,
        comment: String::new(),
        keys: vec!["sys(tem)?\\s+log".into()],
        keys_secondary: Vec::new(),
        regex: None,
        use_regex: true,
        content: "x".into(),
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
    };
    // 重复调用应稳定命中(走缓存路径后语义不变)
    for _ in 0..5 {
        assert!(entry_matches_texts(&insensitive, &["SYSTEM  LOG".into()]));
        assert!(!entry_matches_texts(&insensitive, &["无关".into()]));
    }
    // 同模式改为大小写敏感 → 独立缓存键,大写不再命中
    insensitive.case_sensitive = true;
    assert!(!entry_matches_texts(&insensitive, &["SYSTEM  LOG".into()]));
    assert!(entry_matches_texts(&insensitive, &["sys log".into()]));
}

/// 大小写不敏感的非正则分支:消息侧小写化外提后语义必须与逐条转换一致
#[test]
fn substring_match_case_insensitive_semantics_unchanged() {
    let mut e = WorldEntry {
        id: 1,
        comment: String::new(),
        keys: vec!["KeyWord".into()],
        keys_secondary: vec!["Second".into()],
        regex: None,
        use_regex: false,
        content: "x".into(),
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
    };
    // 关键词大小写与消息大小写任意组合都应命中
    assert!(entry_matches_texts(&e, &["xx keyword yy".into()]));
    assert!(entry_matches_texts(&e, &["xx KEYWORD yy".into()]));
    assert!(entry_matches_texts(&e, &["有 second 后缀".into()]));
    // 副关键词同样生效
    assert!(entry_matches_texts(&e, &["SECOND".into()]));
    assert!(!entry_matches_texts(&e, &["都不含".into()]));
    // 大小写敏感时只有精确大小写命中
    e.case_sensitive = true;
    assert!(entry_matches_texts(&e, &["xx KeyWord yy".into()]));
    assert!(!entry_matches_texts(&e, &["xx keyword yy".into()]));
}

/// 顶层导出格式:depth/order/case_sensitive/sticky/cooldown/probability 全部解析
#[test]
fn parses_full_st_fields() {
    let raw = json!({
        "entries": {
            "0": { "uid": 0, "comment": "深度条目", "keys": ["关键"], "content": "内容", "constant": false, "disable": false, "depth": 3, "order": 50, "caseSensitive": true, "sticky": 2, "cooldown": 5, "probability": 80, "useProbability": true, "position": 1 }
        }
    });
    let entries = collect_entries(&raw);
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e.depth, 3);
    assert_eq!(e.order, 50);
    assert!(e.case_sensitive);
    assert_eq!(e.sticky, 2);
    assert_eq!(e.cooldown, 5);
    assert_eq!(e.probability, 80);
    assert!(e.use_probability);
    assert_eq!(e.position, 1);
}

/// 角色卡导出格式:depth/role 常落在 extensions 内(顶层无同名字段)。
/// 回归:赛马娘卡 95 条条目全部把 depth 放在 extensions,旧实现一律取缺省 4。
/// 注意 depth 是**插入深度**(position=atDepth 用),解析值仍须忠实保留;
/// 关键词扫描窗口另由 scan_depth 承载(见 scan_depth_parsing)。
#[test]
fn parses_depth_and_role_from_extensions() {
    let raw = json!({
        "entries": [
            { "uid": 7, "comment": "ext 深度", "keys": ["关键"], "content": "内容",
              "constant": false, "extensions": { "depth": 2, "role": 1 } },
            { "uid": 8, "comment": "ext 深度 0", "keys": ["关键"], "content": "内容",
              "constant": false, "extensions": { "depth": 0 } },
            { "uid": 9, "comment": "无 depth", "keys": ["关键"], "content": "内容",
              "constant": false }
        ]
    });
    let entries = collect_entries(&raw);
    assert_eq!(entries[0].depth, 2, "extensions.depth 生效");
    assert_eq!(
        entries[0].role.as_deref(),
        Some("user"),
        "extensions.role 数字 1 → user"
    );
    assert_eq!(entries[1].depth, 0, "extensions.depth=0 保留");
    assert_eq!(entries[2].depth, 4, "两者都缺省回退 4");
}

/// 扫描窗口字段 scan_depth:兼容 ST 顶层 scanDepth / 角色卡 extensions.scan_depth;
/// 未声明为 None(由调用方按场景给兜底),与 depth 严格分离。
/// 回归:2026-09-14 吸血鬼卡格式条目 extensions.depth=1 曾被误当窗口,
/// 导致响应格式规范永不注入(卡片报「丢格式」)。
#[test]
fn scan_depth_parsing() {
    let raw = json!({
        "entries": [
            { "uid": 1, "comment": "顶层 scan_depth", "keys": ["k"], "content": "c",
              "constant": false, "scan_depth": 2 },
            { "uid": 2, "comment": "camelCase", "keys": ["k"], "content": "c",
              "constant": false, "scanDepth": 3 },
            { "uid": 3, "comment": "ext", "keys": ["k"], "content": "c",
              "constant": false, "extensions": { "scan_depth": 5, "depth": 1 } },
            { "uid": 4, "comment": "只有深度", "keys": ["k"], "content": "c",
              "constant": false, "extensions": { "depth": 1 } }
        ]
    });
    let entries = collect_entries(&raw);
    assert_eq!(entries[0].scan_depth, Some(2), "顶层 scan_depth 生效");
    assert_eq!(entries[1].scan_depth, Some(3), "scanDepth 驼峰兼容");
    assert_eq!(
        entries[2].scan_depth,
        Some(5),
        "extensions.scan_depth 生效且与 depth=1 分离"
    );
    assert_eq!(entries[2].depth, 1, "同条目 depth 仍独立解析");
    assert_eq!(
        entries[3].scan_depth, None,
        "只声明 depth 时 scan_depth 必须为 None,不得回退成 depth"
    );
}

/// 扫描窗口长度:scan_depth 优先;未声明时用 fallback;0/负值 = 不限制(全部)
#[test]
fn scan_window_len_prefers_scan_depth() {
    let mut e = WorldEntry {
        id: 0,
        comment: String::new(),
        keys: Vec::new(),
        keys_secondary: Vec::new(),
        regex: None,
        use_regex: false,
        content: String::new(),
        constant: false,
        enabled: true,
        position: 0,
        depth: 1,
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
    };
    // 未声明:用调用方兜底(此处 0 = 全部)
    assert_eq!(scan_window_len(&e, 7, 0), 7);
    assert_eq!(scan_window_len(&e, 7, 2), 2, "兜底为正数时按窗口收窄");
    // 声明 scan_depth:覆盖兜底
    e.scan_depth = Some(3);
    assert_eq!(scan_window_len(&e, 7, 0), 3);
    // 0 = 全部
    e.scan_depth = Some(0);
    assert_eq!(scan_window_len(&e, 7, 2), 7);
    // 超过可扫描条数时按条数封顶
    e.scan_depth = Some(99);
    assert_eq!(scan_window_len(&e, 7, 0), 7);
}

/// 顶层字段优先于 extensions(同一份导出两种形态并存时的优先级)
#[test]
fn top_level_depth_and_role_win_over_extensions() {
    let raw = json!({
        "entries": [
            { "uid": 1, "comment": "双写", "keys": ["关键"], "content": "内容",
              "constant": false, "depth": 5, "role": "assistant",
              "extensions": { "depth": 2, "role": 0 } }
        ]
    });
    let entries = collect_entries(&raw);
    assert_eq!(entries[0].depth, 5, "顶层 depth 优先");
    assert_eq!(
        entries[0].role.as_deref(),
        Some("assistant"),
        "顶层 role 优先"
    );
}

/// role 字符串形态与无法识别值:合法字符串归一,非法值退回 None(按位置语义取缺省)
#[test]
fn role_string_and_invalid_forms() {
    let raw = json!({
        "entries": [
            { "uid": 1, "comment": "字符串", "keys": [], "content": "x", "constant": true, "role": " assistant " },
            { "uid": 2, "comment": "非法数字", "keys": [], "content": "x", "constant": true, "role": 9 },
            { "uid": 3, "comment": "非法字符串", "keys": [], "content": "x", "constant": true, "role": "tool" },
            { "uid": 4, "comment": "缺省", "keys": [], "content": "x", "constant": true }
        ]
    });
    let entries = collect_entries(&raw);
    assert_eq!(
        entries[0].role.as_deref(),
        Some("assistant"),
        "两侧空白归一"
    );
    assert!(entries[1].role.is_none(), "非法数字 → None");
    assert!(entries[2].role.is_none(), "非法字符串 → None");
    assert!(entries[3].role.is_none(), "缺省 → None");
}

/// view → value 往返:写回字段与 ST/角色卡兼容(disable 反转、uid/id、depth/order 等)
#[test]
fn view_value_roundtrip() {
    let v = crate::models::types::WorldBookEntryView {
        id: 3,
        comment: "测试".into(),
        keys: vec!["a".into()],
        keys_secondary: vec!["b".into()],
        regex: None,
        use_regex: false,
        constant: true,
        enabled: false,
        content: "内容".into(),
        position: 2,
        depth: 1,
        scan_depth: None,
        order: 100,
        case_sensitive: true,
        sticky: 3,
        cooldown: 0,
        probability: 60,
        use_probability: true,
        role: Some("user".into()),
    };
    let val = view_to_value(&v);
    assert_eq!(val["id"], json!(3));
    assert_eq!(val["uid"], json!(3));
    assert_eq!(val["disable"], json!(true), "enabled=false → disable=true");
    assert_eq!(val["enabled"], json!(false));
    assert_eq!(
        val["keysecondary"],
        json!(["b"]),
        "副关键词写回 ST 字段名 keysecondary"
    );
    assert_eq!(val["position"], json!(2));
    assert_eq!(val["depth"], json!(1));
    assert_eq!(val["order"], json!(100));
    assert_eq!(val["case_sensitive"], json!(true));
    assert_eq!(val["sticky"], json!(3));
    assert_eq!(val["probability"], json!(60));
    assert_eq!(val["use_probability"], json!(true));
    assert_eq!(val["role"], json!("user"), "注入角色写回");
    // 往返:写回后重新解析,新字段保留
    let re = collect_entries(&val);
    assert_eq!(re.len(), 1);
    let re = &re[0];
    assert_eq!(re.depth, 1);
    assert_eq!(re.order, 100);
    assert!(re.case_sensitive);
    assert_eq!(re.sticky, 3);
    assert_eq!(re.probability, 60);
    assert!(re.use_probability);
}

/// WB-D 编辑面 roundtrip:视图必须承载关键词扫描窗口 `scan_depth`(读 / 写 / 未声明三态)。
///
/// 与 `regex`/`role` 的「为空写显式 null」惯例**相反**,这里刻意不写 null:
/// 显式 null(或 0)经 `scan_window_len` 会把窗口从已声明的 scan_depth 打回条目 `depth` 兜底
/// (0 更是「扫全部」),于是旧客户端一次不带该字段的 PUT 就静默改变触发行为。
/// 故 None = 不产出键 = 由 `overlay_view` 保持原值;清空窗口因此无 UI 入口(有意边界)。
#[test]
fn view_roundtrip_scan_depth() {
    let raw = json!({
        "entries": [
            { "uid": 1, "comment": "窗口5", "keys": ["k"], "content": "c", "constant": false,
              "extensions": { "scan_depth": 5, "depth": 1 } },
            { "uid": 2, "comment": "未声明", "keys": ["k"], "content": "c", "constant": false,
              "extensions": { "depth": 2 } }
        ]
    });
    let entries = collect_entries(&raw);
    assert_eq!(entries[0].scan_depth, Some(5), "前置:extensions 形态可解析");

    let declared = entry_to_view(&entries[0]);
    assert_eq!(
        declared.scan_depth,
        Some(5),
        "视图须承载 scan_depth,否则 UI 无编辑入口"
    );
    assert_eq!(declared.depth, 1, "depth 仍是插入深度,与扫描窗口分离");
    let undeclared = entry_to_view(&entries[1]);
    assert_eq!(undeclared.scan_depth, None);

    // 有值 → 写顶层 scan_depth(解析优先级顶层 > scanDepth > extensions,顶层遮蔽 extensions 属已知形态)
    let val = view_to_value(&declared);
    assert_eq!(val["scan_depth"], json!(5));

    // 无值 → 不得产出该键,序列化亦省略
    let val = view_to_value(&undeclared);
    assert!(
        val.get("scan_depth").is_none(),
        "None 不得写显式 null/0:会把已声明窗口打回 depth 兜底"
    );
    let serialized = serde_json::to_value(&undeclared).unwrap();
    assert!(
        serialized.get("scan_depth").is_none(),
        "线格式省略未声明字段"
    );

    // 端到端:不带窗口的视图叠加到 scan_depth=5 的原条目 → 原值保留
    let mut stale = declared.clone();
    stale.scan_depth = None;
    let mut entries_value = raw["entries"].clone();
    merge_entries_into(&mut entries_value, &[stale], &[]);
    let after = collect_entries(&json!({ "entries": entries_value }));
    assert_eq!(
        after[0].scan_depth,
        Some(5),
        "PUT 不带 scan_depth 必须保持原窗口"
    );

    // 往返:写回后重新解析仍读到窗口
    let re = collect_entries(&view_to_value(&declared));
    assert_eq!(re[0].scan_depth, Some(5));
}

/// 显式 removed 才删除:对象 map 形态,未列出条目一律保留
#[test]
fn merge_entries_into_removes_only_explicit_uids() {
    let mut entries_value = json!({
        "name": "小兔子",
        "0": { "uid": 0, "comment": "保留", "keys": ["a"], "content": "A", "constant": false },
        "1": { "uid": 1, "comment": "删除", "keys": ["b"], "content": "B", "constant": false },
        "2": { "uid": 2, "comment": "替换", "keys": ["c"], "content": "旧C", "constant": false }
    });
    let views = vec![test_view(0, "保留", "A"), test_view(2, "替换", "新C")];
    merge_entries_into(&mut entries_value, &views, &[1]);
    let map = entries_value.as_object().unwrap();
    assert!(map.contains_key("name"), "非条目字段 name 必须保留");
    assert!(map.contains_key("0"), "仍在视图中的条目必须保留");
    assert!(!map.contains_key("1"), "removed 中的条目必须删除");
    assert!(map.contains_key("2"), "仍在视图中的条目必须保留");
    assert_eq!(map["2"]["content"], json!("新C"), "条目内容必须更新");
    assert_eq!(map.len(), 3, "仅剩 name + 2 条条目");
}

/// 窗口期并发写入:不在视图、也不在 removed 的条目必须保留(核心行为变更)
#[test]
fn merge_entries_into_keeps_entries_outside_view() {
    let mut entries_value = json!({
        "0": { "uid": 0, "comment": "用户打开编辑器时已有", "keys": ["a"], "content": "A" },
        "1": { "uid": 1, "comment": "窗口期模型写入", "keys": ["b"], "content": "B" },
        "2": { "uid": 2, "comment": "用户改过", "keys": ["c"], "content": "旧C" }
    });
    merge_entries_into(&mut entries_value, &[test_view(2, "用户改过", "新C")], &[]);
    let map = entries_value.as_object().unwrap();
    assert!(map.contains_key("0"), "未列出条目必须保留");
    assert!(map.contains_key("1"), "窗口期新增条目不得被旧快照删除");
    assert_eq!(map["2"]["content"], json!("新C"));
    assert_eq!(map.len(), 3);
}

/// 数组形态(角色卡内嵌书常见)同样只删 removed,未列出条目保留且未知字段不丢
#[test]
fn merge_entries_into_array_keeps_unlisted_entries() {
    let mut entries_value = json!([
        { "uid": 0, "comment": "保留", "keys": ["a"], "content": "A", "extensions": { "depth": 3 } },
        { "uid": 1, "comment": "改", "keys": ["b"], "content": "旧B" },
        { "uid": 2, "comment": "删", "keys": ["c"], "content": "C" }
    ]);
    merge_entries_into(&mut entries_value, &[test_view(1, "改", "新B")], &[2]);
    let arr = entries_value.as_array().unwrap();
    assert_eq!(arr.len(), 2, "数组形态只删 removed");
    let kept = arr.iter().find(|e| e["uid"] == json!(0)).unwrap();
    assert_eq!(kept["content"], json!("A"), "未列出条目保留");
    assert_eq!(
        kept["extensions"]["depth"],
        json!(3),
        "视图未承载的 extensions 必须保留"
    );
    let edited = arr.iter().find(|e| e["uid"] == json!(1)).unwrap();
    assert_eq!(edited["content"], json!("新B"));
    assert!(
        !arr.iter().any(|e| e["uid"] == json!(2)),
        "removed 必须删除"
    );
}

/// added 撞车:本地新增 id 与窗口期模型条目同号时,服务端无条件重分配,两者都存活
#[test]
fn assign_added_uids_avoids_collision_with_concurrent_entry() {
    let mut entries_value = json!({
        "5": { "uid": 5, "comment": "旧条目", "keys": ["a"], "content": "A" },
        "6": { "uid": 6, "comment": "窗口期模型新建", "keys": ["b"], "content": "B" }
    });
    let mut views = vec![test_view(6, "本地新增", "本地内容")];
    assign_added_uids(&entries_value, &mut views, &[6]);
    assert_eq!(views[0].id, 7, "撞号的 added 行必须重分配到 max+1");
    merge_entries_into(&mut entries_value, &views, &[]);
    let map = entries_value.as_object().unwrap();
    assert_eq!(
        map["6"]["content"],
        json!("B"),
        "窗口期模型条目不得被本地新增行覆盖"
    );
    assert_eq!(map["7"]["content"], json!("本地内容"));
    assert_eq!(map.len(), 3);
}

// ============ ST-Prompt-Template 装饰器解析 ============

/// 开头连续 @@ 行被剥离为 decorators,clean_content 不含装饰器行
#[test]
fn parses_leading_decorators() {
    let content =
        "@@if variables.affection > 50\n@@var emotion = warm\n这是正文第一行。\n这是第二行。";
    let (decorators, clean) = parse_decorators(content);
    assert_eq!(
        decorators,
        vec!["@@if variables.affection > 50", "@@var emotion = warm"]
    );
    assert_eq!(clean, "这是正文第一行。\n这是第二行。");
    // 无参数装饰器
    let (d2, _) = parse_decorators("@@activate\n正文");
    assert_eq!(d2, vec!["@@activate"]);
}

/// 装饰器区在首个非装饰器行或空行处停止;后续 @@ 行保留为内容
#[test]
fn stops_decorator_section_at_blank_or_plain_line() {
    // 空行打断
    let (d, c) = parse_decorators("@@if x > 1\n\n@@if y > 2\n正文");
    assert_eq!(d, vec!["@@if x > 1"]);
    assert_eq!(c, "\n@@if y > 2\n正文");
    // 非装饰器行打断
    let (d2, c2) = parse_decorators("@@activate\n正文\n@@if x > 1");
    assert_eq!(d2, vec!["@@activate"]);
    assert_eq!(c2, "正文\n@@if x > 1");
}

/// @@@ 转义:字面 @@ 保留为内容,不再当作装饰器
#[test]
fn triple_at_escapes_decorator() {
    let (d, c) = parse_decorators("@@@activate\n@@if x > 1\n正文");
    assert_eq!(d, vec!["@@if x > 1"]);
    assert_eq!(c, "@@activate\n正文");
    // 无 @@ 前缀的普通内容 → 无装饰器,内容原样
    let (d2, c2) = parse_decorators("纯文本\n@@if x > 1");
    assert!(d2.is_empty());
    assert_eq!(c2, "纯文本\n@@if x > 1");
}

/// collect_entries 解析装饰器:存入条目、content 为 clean_content
#[test]
fn collect_entries_stores_decorators() {
    let raw = json!({ "entries": [
        { "uid": 0, "comment": "条件人设", "content": "@@if variables.affection > 50\n这是正文", "constant": true, "disable": false }
    ] });
    let entries = collect_entries(&raw);
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e.decorators, vec!["@@if variables.affection > 50"]);
    assert_eq!(e.content, "这是正文");
}

/// 装饰器为空的内容仍保持可解析(无脏数据)
#[test]
fn parse_decorators_empty_and_plain() {
    let (d, c) = parse_decorators("");
    assert!(d.is_empty());
    assert_eq!(c, "");
    let (d2, c2) = parse_decorators("@@if x > 1");
    assert_eq!(d2, vec!["@@if x > 1"]);
    assert_eq!(c2, "");
}

// ============ 条目装饰器判定辅助(EntryDecorators) ============

/// has/arg 按装饰器名判定,参数取第一个空格后内容
#[test]
fn entry_decorators_has_and_arg() {
    let e = WorldEntry {
        id: 0,
        comment: "条件".into(),
        keys: vec![],
        keys_secondary: vec![],
        regex: None,
        use_regex: false,
        content: "正文".into(),
        constant: true,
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
        decorators: vec![
            "@@if variables.affection > 50".into(),
            "@@var emotion".into(),
        ],
        st: Default::default(),
    };
    let d = parse_entry_decorators(&e);
    assert!(d.has("@@if"));
    assert!(d.has("@@var"));
    assert!(!d.has("@@unless"));
    assert!(d.has_any(&["@@when", "@@if"]));
    assert!(!d.has_any(&["@@when", "@@unless"]));
    assert_eq!(d.arg("@@if"), Some("variables.affection > 50"));
    assert_eq!(d.arg("@@var"), Some("emotion"));
    assert_eq!(d.arg("@@missing"), None);
    // all / args 一一对应
    assert_eq!(d.all.len(), 2);
    assert_eq!(
        d.args,
        vec![
            "variables.affection > 50".to_string(),
            "emotion".to_string()
        ]
    );
}

/// 无装饰器条目 → 空判定;无参数装饰器 → 参数为空串
#[test]
fn entry_decorators_empty_and_no_arg() {
    let e = WorldEntry {
        id: 0,
        comment: "普通".into(),
        keys: vec![],
        keys_secondary: vec![],
        regex: None,
        use_regex: false,
        content: "正文".into(),
        constant: true,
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
        decorators: vec![],
        st: Default::default(),
    };
    let d = parse_entry_decorators(&e);
    assert!(!d.has("@@if"));
    assert!(!d.has_any(&["@@if"]));
    assert!(d.arg("@@if").is_none());
    assert!(d.all.is_empty());
    assert!(d.args.is_empty());
    // 无参数装饰器
    let e2 = WorldEntry {
        decorators: vec!["@@activate".into()],
        ..e
    };
    let d2 = parse_entry_decorators(&e2);
    assert_eq!(d2.arg("@@activate"), Some(""));
}

/// Phase 1: use_probability 默认 true(对齐 ST world-info.js:5644),显式 false 生效,
/// 且 sticky/cooldown/delay/case_sensitive/match_whole_words/probability/useProbability 均支持 extensions 回退
#[test]
fn use_probability_defaults_true_and_extensions_fallbacks_work() {
    let raw = json!({
        "entries": [
            {
                "uid": 1,
                "keys": ["默认概率"],
                "content": "默认开启概率",
                "probability": 60
            },
            {
                "uid": 2,
                "keys": ["顶层关闭"],
                "content": "显式关闭",
                "probability": 10,
                "use_probability": false
            },
            {
                "uid": 3,
                "keys": ["扩展回退"],
                "content": "全字段来自 extensions",
                "extensions": {
                    "sticky": 3,
                    "cooldown": 2,
                    "delay": 4,
                    "case_sensitive": true,
                    "match_whole_words": true,
                    "probability": 42,
                    "useProbability": false
                }
            },
            {
                "uid": 4,
                "keys": ["顶层覆盖扩展"],
                "content": "顶层优先于 extensions",
                "sticky": 5,
                "cooldown": 1,
                "case_sensitive": false,
                "extensions": {
                    "sticky": 9,
                    "cooldown": 9,
                    "case_sensitive": true
                }
            }
        ]
    });
    let entries = collect_entries(&raw);
    let by_id = |id: i64| entries.iter().find(|e| e.id == id).unwrap();

    let e1 = by_id(1);
    assert!(e1.use_probability, "省略 use_probability 时默认 true");
    assert_eq!(e1.probability, 60);
    assert!(!entry_probability_pass(e1, 80));
    assert!(entry_probability_pass(e1, 20));

    let e2 = by_id(2);
    assert!(!e2.use_probability, "顶层显式 use_probability: false 生效");
    assert!(entry_probability_pass(e2, 99));

    let e3 = by_id(3);
    assert_eq!(e3.sticky, 3);
    assert_eq!(e3.cooldown, 2);
    assert_eq!(e3.st.delay, 4);
    assert!(e3.case_sensitive);
    assert!(e3.st.match_whole_words);
    assert_eq!(e3.probability, 42);
    assert!(!e3.use_probability, "extensions.useProbability: false 生效");

    let e4 = by_id(4);
    assert_eq!(e4.sticky, 5, "顶层 sticky 优先于 extensions");
    assert_eq!(e4.cooldown, 1, "顶层 cooldown 优先于 extensions");
    assert!(!e4.case_sensitive, "顶层 case_sensitive 优先于 extensions");
}
