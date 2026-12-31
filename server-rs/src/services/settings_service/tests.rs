// settings_service 测试：自 mod.rs 搬出（C-2F-1，纯搬运）。
// 首行 #![cfg(test)] 是 check-arch productionLineCount 的生产区切分标记，勿移。
#![cfg(test)]

use super::params::{
    default_literary_reflect_prompt, default_literary_roleplay_agent_prompt,
    default_reflect_prompt, LEGACY_LITERARY_REFLECT_ENHANCEMENT_V1,
    LEGACY_LITERARY_RP_ENHANCEMENT_V1, LEGACY_REFLECT_PROMPT_V1, LEGACY_REFLECT_PROMPT_V2,
    LEGACY_ROLEPLAY_AGENT_PROMPT_V1, LEGACY_ROLEPLAY_AGENT_PROMPT_V2,
    LEGACY_ROLEPLAY_AGENT_PROMPT_V3, LITERARY_NOTE, LITERARY_REFLECT_ENHANCEMENT,
    LITERARY_RP_ENHANCEMENT, LITERARY_TAIL,
};
use super::prompts_literary::{
    LITERARY_STYLE_CLASSICAL, LITERARY_STYLE_HARDBOILED, LITERARY_STYLE_LIGHTNOVEL,
    LITERARY_STYLE_PLAIN,
};
use super::*;
use crate::config::AppConfig;
use crate::utils::test_support::TempDataDir;

#[test]
fn test_normalize_base_url() {
    // 无协议 → 补 https
    assert_eq!(
        normalize_base_url("api.openai.com"),
        "https://api.openai.com/v1"
    );
    // 有协议无路径 → 补 /v1
    assert_eq!(
        normalize_base_url("https://api.openai.com"),
        "https://api.openai.com/v1"
    );
    // 已带 /v1 → 保持不变(去尾部斜杠)
    assert_eq!(
        normalize_base_url("https://api.deepseek.com/v1/"),
        "https://api.deepseek.com/v1"
    );
    assert_eq!(
        normalize_base_url("https://api.deepseek.com/v1"),
        "https://api.deepseek.com/v1"
    );
    // 已有其他路径 → 不补 /v1
    assert_eq!(
        normalize_base_url("https://openrouter.ai/api/v1"),
        "https://openrouter.ai/api/v1"
    );
    // 本机地址 → 补 http + /v1
    assert_eq!(
        normalize_base_url("localhost:11434"),
        "http://localhost:11434/v1"
    );
    assert_eq!(
        normalize_base_url("http://localhost:11434"),
        "http://localhost:11434/v1"
    );
    assert_eq!(
        normalize_base_url("127.0.0.1:1234"),
        "http://127.0.0.1:1234/v1"
    );
    // 空输入
    assert_eq!(normalize_base_url("   "), "");
}

/// 端点后缀剥离(A 档,2026-10-01):用户在设置里粘贴的常是**完整端点 URL**
/// (控制台文档形态),连接器把 base 当目录再拼端点 —— 不剥离就会拼出
/// `…/chat/completions/models` 一类双段路径。真实事故:百炼 workspace 端点
/// 被整体粘入 → 模型列表静默回退成 1 个当前模型。
#[test]
fn strip_endpoint_suffix_covers_full_endpoint_paste() {
    use crate::connectors::openai_compatible::{
        API_STYLE_ANTHROPIC, API_STYLE_CHAT, API_STYLE_RESPONSES,
    };
    // 完整端点 + 方言推断
    let (u, s) = strip_endpoint_suffix(
        "https://ws-x.cn-beijing.maas.aliyuncs.com/compatible-mode/v1/chat/completions",
    );
    assert_eq!(
        u,
        "https://ws-x.cn-beijing.maas.aliyuncs.com/compatible-mode/v1"
    );
    assert_eq!(s, Some(API_STYLE_CHAT));
    // 尾部斜杠也要能匹配(trim 后再剥)
    let (u, s) = strip_endpoint_suffix("https://api.example.com/v1/chat/completions/");
    assert_eq!(u, "https://api.example.com/v1");
    assert_eq!(s, Some(API_STYLE_CHAT));
    // Responses / Anthropic(含 /v1/messages 先于 /messages 的顺序)
    let (u, s) = strip_endpoint_suffix(
        "https://ws-x.cn-beijing.maas.aliyuncs.com/compatible-mode/v1/responses",
    );
    assert_eq!(
        u,
        "https://ws-x.cn-beijing.maas.aliyuncs.com/compatible-mode/v1"
    );
    assert_eq!(s, Some(API_STYLE_RESPONSES));
    let (u, s) = strip_endpoint_suffix("https://api.anthropic.com/v1/messages");
    assert_eq!(u, "https://api.anthropic.com");
    assert_eq!(s, Some(API_STYLE_ANTHROPIC));
    let (u, s) = strip_endpoint_suffix(
        "https://ws-x.aliyuncs.com/api/v2/apps/claude-code-proxy/v1/messages",
    );
    assert_eq!(u, "https://ws-x.aliyuncs.com/api/v2/apps/claude-code-proxy");
    assert_eq!(s, Some(API_STYLE_ANTHROPIC));
    // /models 也剥(仅剥地址,不改方言)
    let (u, s) = strip_endpoint_suffix("https://api.example.com/v1/models");
    assert_eq!(u, "https://api.example.com/v1");
    assert_eq!(s, None);
    // 正常 base 不动;去尾斜杠后原样返回
    let (u, s) = strip_endpoint_suffix("https://api.deepseek.com/v1/");
    assert_eq!(u, "https://api.deepseek.com/v1");
    assert_eq!(s, None);
    // 剥离后再走常规规范化(无路径补 /v1 等)
    assert_eq!(
        normalize_base_url("https://api.openai.com/v1/chat/completions"),
        "https://api.openai.com/v1"
    );
    assert_eq!(
        normalize_base_url("api.deepseek.com/chat/completions"),
        "https://api.deepseek.com/v1"
    );
}

/// 方言推断只填补默认档;显式非默认档不被覆盖;两轮 sanitize 幂等(2026-10-01 批次)。
#[test]
fn sanitize_infers_api_style_and_is_idempotent() {
    use crate::connectors::openai_compatible::{
        API_STYLE_ANTHROPIC, API_STYLE_CHAT, API_STYLE_RESPONSES,
    };
    let mut p = ConnectionProfile {
        id: "c".to_string(),
        name: "连接".to_string(),
        connector_type: CONNECTOR_TYPE_OPENAI.to_string(),
        base_url: "https://ws-x/compatible-mode/v1/responses".to_string(),
        api_key: "sk".to_string(),
        model: "m".to_string(),
        api_style: String::new(),
        enabled: true,
        supports_vision: false,
        supports_structured_output: false,
        supports_prefix_completion: false,
        supports_mid_conversation_system: false,
        image_auto_split: false,
    };
    p.sanitize(0);
    assert_eq!(p.base_url, "https://ws-x/compatible-mode/v1");
    assert_eq!(p.api_style, API_STYLE_RESPONSES, "后缀推断应写入方言");
    // 幂等:第二轮 base 已无后缀,方言保持
    p.sanitize(0);
    assert_eq!(p.api_style, API_STYLE_RESPONSES);
    // 显式非默认档不被推断覆盖(URL 后缀与显式档冲突时,以显式档为准)
    p.base_url = "https://api.anthropic.com/v1/messages".to_string();
    p.api_style = API_STYLE_CHAT.to_string(); // chat 属默认档 → 会被推断改写
    p.sanitize(0);
    assert_eq!(p.api_style, API_STYLE_ANTHROPIC);
    let mut q = ConnectionProfile {
        api_style: API_STYLE_RESPONSES.to_string(),
        ..p.clone()
    };
    q.base_url = "https://api.anthropic.com/v1/messages".to_string();
    q.sanitize(0);
    assert_eq!(
        q.api_style, API_STYLE_RESPONSES,
        "显式非默认档不被 URL 后缀推断覆盖"
    );
}

/// 临时数据目录(测试隔离用;作用域结束自动清理)
fn tmp_dir(tag: &str) -> TempDataDir {
    TempDataDir::new(&format!("settings-test-{tag}"))
}

/// 目标连接器类型解析(批次 4):`openai_base_url` 的环境默认值本身非空,故
/// 「配置完成」的判据必须是**地址 + 密钥都非空** —— 只看地址会让全新安装与测试环境
/// 一启动就切到必然失败的真实连接器(2026-09-22 实测:该口径写错会让 tasks.rs 21 个目标全红)。
#[test]
fn resolve_connector_target_requires_address_and_key() {
    let mut p = ConnectionProfile {
        id: "c".to_string(),
        name: "连接".to_string(),
        connector_type: CONNECTOR_TYPE_OPENAI.to_string(),
        base_url: "https://api.openai.com/v1".to_string(),
        api_key: String::new(),
        model: "m".to_string(),
        api_style: crate::connectors::openai_compatible::API_STYLE_CHAT.to_string(),
        enabled: true,
        supports_vision: false,
        supports_structured_output: false,
        supports_prefix_completion: false,
        supports_mid_conversation_system: false,
        image_auto_split: false,
    };
    // 只有地址(环境默认值即如此)→ 保持 mock,不切真实连接器
    assert_eq!(resolve_connector_target(Some(&p), "mock"), "mock");
    // 地址 + 密钥都填了 → 切真实连接器
    p.api_key = "sk-x".to_string();
    assert_eq!(
        resolve_connector_target(Some(&p), "mock"),
        CONNECTOR_TYPE_OPENAI
    );
    // 显式声明 mock 的连接永远保持 mock(演示模式是用户的明确选择)
    p.connector_type = CONNECTOR_TYPE_MOCK.to_string();
    assert_eq!(
        resolve_connector_target(Some(&p), CONNECTOR_TYPE_OPENAI),
        "mock"
    );
    // 没有可用连接(全停用 / 删空)→ mock
    assert_eq!(
        resolve_connector_target(None, CONNECTOR_TYPE_OPENAI),
        "mock"
    );
    // 当前已是真实连接器且凭据没配齐 → 不主动降级
    p.connector_type = CONNECTOR_TYPE_OPENAI.to_string();
    p.api_key = String::new();
    assert_eq!(
        resolve_connector_target(Some(&p), CONNECTOR_TYPE_OPENAI),
        CONNECTOR_TYPE_OPENAI
    );
}

/// 最小 AppConfig(仅供设置加载/保存测试;不读环境变量,避免受本机 .env 影响)
fn test_cfg() -> AppConfig {
    crate::config::test_config()
}

/// API Key 落盘应为密文(文件不含明文),load 后还原为明文。
///
/// **只在 Windows 成立**:密文落盘依赖平台安全凭据存储(Windows DPAPI;Android 由
/// Keystore 承接),无存储的平台按设计**拒绝**写回明文 API Key(见 `secret_store::protect`)——
/// 那条拒绝路径由 `secret_store::non_windows_rejects_plaintext_by_default` 单独锁定,
/// 故此处不重复覆盖(2026-09-27 Linux 档实测:非 Windows 平台上本用例在 save 处即失败)。
#[cfg(windows)]
#[test]
fn api_key_is_encrypted_on_disk_and_restored_on_load() {
    let dir = tmp_dir("enc");
    let mut s = RuntimeSettings::from_config(&test_cfg());
    // 本批次起 connections 才是真源,扁平字段是它的派生视图 → 写 Key 要写默认连接
    s.connections[0].api_key = "sk-secret-value-9999".to_string();
    s.save(&dir).unwrap();

    let raw = std::fs::read_to_string(dir.join("settings.json")).unwrap();
    assert!(
        !raw.contains("sk-secret-value-9999"),
        "settings.json 不应包含明文 API Key"
    );

    let loaded = RuntimeSettings::load(&dir, &test_cfg());
    assert_eq!(
        loaded.openai_api_key, "sk-secret-value-9999",
        "load 应还原明文"
    );
}

/// 旧版明文 settings.json:可正常读取,且 load 时自动就地迁移为密文
#[test]
fn legacy_plaintext_settings_are_migrated_on_load() {
    let dir = tmp_dir("migrate");
    let mut s = RuntimeSettings::from_config(&test_cfg());
    // 绕过 save 的加密直接写旧版明文文件:顶层与默认连接都写明文(旧文件两处都会是明文)
    s.connections[0].api_key = "sk-legacy-plain-1234".to_string();
    s.apply_active_projection();
    // 绕过 save 的加密,直接写旧版明文文件
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&s).unwrap(),
    )
    .unwrap();

    let loaded = RuntimeSettings::load(&dir, &test_cfg());
    assert_eq!(
        loaded.openai_api_key, "sk-legacy-plain-1234",
        "旧版明文应能正常读取"
    );
    // 「load 时就地迁移为密文」依赖平台安全凭据存储(Windows DPAPI / Android Keystore);
    // 无存储的平台按设计**拒绝**明文写回(见 `secret_store::protect`,并有独立用例锁定),
    // 故该断言只在 Windows 成立。
    #[cfg(windows)]
    {
        let raw = std::fs::read_to_string(dir.join("settings.json")).unwrap();
        assert!(
            !raw.contains("sk-legacy-plain-1234"),
            "load 后应已就地迁移为密文: {raw}"
        );
    }
    // 迁移后再次 load 仍应得到同一明文(有存储平台读的是密文,无存储平台读的仍是明文,
    // 两种情形都必须读出同一值)
    let again = RuntimeSettings::load(&dir, &test_cfg());
    assert_eq!(again.openai_api_key, "sk-legacy-plain-1234");
}

/// 未配置 Key:落盘保持空串,不产生密文噪声
#[test]
fn empty_api_key_stays_empty() {
    let dir = tmp_dir("empty");
    let mut s = RuntimeSettings::from_config(&test_cfg());
    s.openai_api_key = String::new();
    s.save(&dir).unwrap();
    let loaded = RuntimeSettings::load(&dir, &test_cfg());
    assert!(loaded.openai_api_key.is_empty(), "空 Key 应保持空");
}

#[test]
fn render_html_defaults_on_and_respects_existing_opt_out() {
    let dir = tmp_dir("render-html-default");
    let cfg = test_cfg();
    let mut settings = RuntimeSettings::load(&dir, &cfg);
    assert!(settings.render_html);
    settings.render_html = false;
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string(&settings).unwrap(),
    )
    .unwrap();
    assert!(!RuntimeSettings::load(&dir, &cfg).render_html);
}

/// 旧版 settings.json 缺少 render_html 时应兼容加载并默认关闭。
#[test]
fn legacy_settings_without_render_html_default_to_false() {
    let dir = tmp_dir("legacy-render-html");
    let s = RuntimeSettings::from_config(&test_cfg());
    let mut json = serde_json::to_value(&s).unwrap();
    json.as_object_mut().unwrap().remove("render_html");
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&json).unwrap(),
    )
    .unwrap();

    let loaded = RuntimeSettings::load(&dir, &test_cfg());
    assert!(!loaded.render_html, "旧配置缺省时 HTML 渲染必须关闭");
}

/// 记忆设置(落地项 2):默认 关闭蒸馏 / 注入上限 8;
/// 旧版 settings.json 缺字段时 serde default 补齐;越界值钳回默认;保存往返还原。
#[test]
fn memory_settings_defaults_clamp_and_roundtrip() {
    let cfg = test_cfg();
    let s = RuntimeSettings::from_config(&cfg);
    assert!(!s.memory_distill_enabled, "蒸馏默认关闭");
    assert_eq!(s.memory_inject_limit, 8, "注入上限默认 8");
    assert_eq!(s.memory_inject_char_budget, 2000, "字符预算默认 2000");
    assert_eq!(s.memory_max_entries, 200, "每角色容量默认 200");

    // 旧版配置缺字段:serde default 补齐,行为与默认一致
    let dir = tmp_dir("memory-legacy");
    let mut json = serde_json::to_value(&s).unwrap();
    json.as_object_mut()
        .unwrap()
        .remove("memory_distill_enabled");
    json.as_object_mut().unwrap().remove("memory_inject_limit");
    json.as_object_mut()
        .unwrap()
        .remove("memory_inject_char_budget");
    json.as_object_mut().unwrap().remove("memory_max_entries");
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&json).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir, &cfg);
    assert!(!loaded.memory_distill_enabled);
    assert_eq!(loaded.memory_inject_limit, 8);
    assert_eq!(loaded.memory_inject_char_budget, 2000);
    assert_eq!(loaded.memory_max_entries, 200);

    // 越界钳回默认;0 合法(关闭注入/不限制淘汰)
    let dir2 = tmp_dir("memory-clamp");
    let mut s2 = RuntimeSettings::from_config(&cfg);
    s2.memory_distill_enabled = true;
    s2.memory_inject_limit = 500;
    s2.memory_inject_char_budget = 999_999;
    s2.memory_max_entries = 999_999;
    s2.save(&dir2).unwrap();
    let loaded2 = RuntimeSettings::load(&dir2, &cfg);
    assert!(loaded2.memory_distill_enabled, "开关应保存往返还原");
    assert_eq!(loaded2.memory_inject_limit, 8, "越界上限应钳回 8");
    assert_eq!(
        loaded2.memory_inject_char_budget, 2000,
        "越界预算应钳回 2000"
    );
    assert_eq!(loaded2.memory_max_entries, 200, "越界容量应钳回 200");

    let dir3 = tmp_dir("memory-zero");
    let mut s3 = RuntimeSettings::from_config(&cfg);
    s3.memory_inject_limit = 0;
    s3.memory_inject_char_budget = 0;
    s3.memory_max_entries = 0;
    s3.save(&dir3).unwrap();
    let loaded3 = RuntimeSettings::load(&dir3, &cfg);
    assert_eq!(loaded3.memory_inject_limit, 0, "0 是合法值(关闭注入)");
    assert_eq!(loaded3.memory_inject_char_budget, 0, "0 合法(不限制预算)");
    assert_eq!(loaded3.memory_max_entries, 0, "0 合法(不淘汰)");
}

/// embedding 向量化配置:默认关闭且空;旧配置缺字段 serde default 补齐;
/// Key 落盘加密、load 解密还原;维度越界回退 0(自动探测);合法值往返。
///
/// **只在 Windows 成立**:后半段(写入非空 Key 后 `save`/`load` 往返、越界值经 save 钳回)
/// 依赖平台安全凭据存储(Windows DPAPI / Android Keystore)——无存储的平台在 `save`
/// 写非空 Key 时按设计报错(见 `secret_store::protect`,拒绝行为有独立用例锁定)。
/// 前半段(默认值 / 旧配置缺字段补默认)是平台无关的,但与本用例的其余断言同处一体,
/// 单独拆出会让用例名与内容脱节,故整体按平台门控。
#[cfg(windows)]
#[test]
fn embedding_settings_defaults_clamp_and_roundtrip() {
    let cfg = test_cfg();
    let s = RuntimeSettings::from_config(&cfg);
    assert!(!s.embedding_enabled, "向量化默认关闭");
    assert!(s.embedding_base_url.is_empty());
    assert!(s.embedding_api_key.is_empty());
    assert!(s.embedding_model.is_empty());
    assert_eq!(s.embedding_dim, 0, "维度默认 0 = 自动探测");

    // 旧版 settings.json 缺 embedding 字段:serde default 补齐
    let dir = tmp_dir("embedding-legacy");
    let mut json = serde_json::to_value(&s).unwrap();
    for k in [
        "embedding_enabled",
        "embedding_base_url",
        "embedding_api_key",
        "embedding_model",
        "embedding_dim",
    ] {
        json.as_object_mut().unwrap().remove(k);
    }
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&json).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir, &cfg);
    assert!(!loaded.embedding_enabled);
    assert_eq!(loaded.embedding_dim, 0);

    // 往返:Key 加密落盘但内存明文可还原;维度合法值保留
    let dir2 = tmp_dir("embedding-roundtrip");
    let mut s2 = RuntimeSettings::from_config(&cfg);
    s2.embedding_enabled = true;
    s2.embedding_base_url = "https://api.example.com/v1".into();
    s2.embedding_api_key = "sk-embed-secret-1234".into();
    s2.embedding_model = "text-embedding-3-small".into();
    s2.embedding_dim = 1536;
    s2.save(&dir2).unwrap();
    // 落盘副本必须是密文(不出现明文 Key)
    let raw = std::fs::read_to_string(dir2.join("settings.json")).unwrap();
    assert!(
        !raw.contains("sk-embed-secret-1234"),
        "embedding Key 不应以明文落盘"
    );
    let loaded2 = RuntimeSettings::load(&dir2, &cfg);
    assert!(loaded2.embedding_enabled, "开关往返还原");
    assert_eq!(
        loaded2.embedding_api_key, "sk-embed-secret-1234",
        "Key 解密还原"
    );
    assert_eq!(loaded2.embedding_model, "text-embedding-3-small");
    assert_eq!(loaded2.embedding_dim, 1536);

    // 维度越界回退 0(自动探测)
    let dir3 = tmp_dir("embedding-clamp");
    let mut s3 = RuntimeSettings::from_config(&cfg);
    s3.embedding_dim = 99_999;
    s3.save(&dir3).unwrap();
    assert_eq!(
        RuntimeSettings::load(&dir3, &cfg).embedding_dim,
        0,
        "越界维度应回退 0"
    );
}

#[test]
fn prompt_config_serde_wire_format_unchanged() {
    // roleplay 扁平字段:transparent = 裸字符串,与旧 String 线格式一致
    let rp = RoleplayPromptConfig("扮演人设词".into());
    assert_eq!(
        serde_json::to_string(&rp).unwrap(),
        "\"扮演人设词\"",
        "RoleplayPromptConfig 应序列化为裸字符串"
    );
    let back: RoleplayPromptConfig =
        serde_json::from_str("\"扮演人设词\"").expect("旧格式裸字符串应可反序列化");
    assert_eq!(back, rp);
    // 完整 RuntimeSettings 旧格式往返:扁平字符串字段读入→写回,键与值类型不变
    let cfg = test_cfg();
    let dir = tmp_dir("prompt-wire");
    let mut legacy = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
    legacy["agent_system_prompt"] = serde_json::Value::from("旧版人设词 {{char}}");
    legacy.as_object_mut().unwrap().remove("task");
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&legacy).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir, &cfg);
    assert_eq!(
        loaded.agent_system_prompt,
        RoleplayPromptConfig("旧版人设词 {{char}}".into()),
        "旧格式扁平字符串应原样读入"
    );
    loaded.save(&dir).unwrap();
    let written: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("settings.json")).unwrap()).unwrap();
    assert_eq!(
        written["agent_system_prompt"],
        serde_json::Value::from("旧版人设词 {{char}}"),
        "写回应保持裸字符串形态"
    );
    assert!(written.get("task").is_none());
}

#[test]
fn retired_task_switches_are_ignored_on_load() {
    let cfg = test_cfg();
    let dir = tmp_dir("retired-task-switches");
    let mut legacy = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
    let obj = legacy.as_object_mut().unwrap();
    // 旧扁平字段与旧覆盖层字段一并回灌(模拟升级前落盘的 settings.json)
    obj.insert("task_persona_full".into(), serde_json::json!(true));
    obj.insert("task_prompt_inject_enabled".into(), serde_json::json!(true));
    obj.insert(
        "task".into(),
        serde_json::json!({
            "task_persona_full": true,
            "task_prompt_inject_enabled": true
        }),
    );
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&legacy).unwrap(),
    )
    .unwrap();
    // 不 panic、不缺字段:两字段已不在线格式里,忽略后其余设置照常读入
    let loaded = RuntimeSettings::load(&dir, &cfg);
    let public = serde_json::to_value(&loaded).unwrap();
    for key in ["task", "task_persona_full", "task_prompt_inject_enabled"] {
        assert!(public.get(key).is_none(), "{key} unexpectedly reactivated");
    }
    assert_eq!(
        loaded.agent_system_prompt,
        RuntimeSettings::from_config(&cfg).agent_system_prompt
    );
}

#[test]
fn archived_style_settings_never_rewrite_prompts_on_load_or_resave() {
    let cfg = test_cfg();
    let dir = tmp_dir("archived-templates");
    for (system, reflection) in [
        (default_roleplay_agent_prompt(), default_reflect_prompt()),
        (
            default_literary_roleplay_agent_prompt(),
            default_literary_reflect_prompt(),
        ),
        (
            "  原样\n{{char}} 禁词 【文学增强纪律】\r\n ".to_string(),
            "  我写的规则\n".to_string(),
        ),
        (String::new(), String::new()),
    ] {
        let mut s = RuntimeSettings::from_config(&cfg);
        s.literary_bundle_enabled = true;
        s.agent_system_prompt = RoleplayPromptConfig(system.clone());
        s.reflect_prompt = reflection.clone();
        s.save(&dir).unwrap();
        for _ in 0..2 {
            let loaded = RuntimeSettings::load(&dir, &cfg);
            assert_eq!(loaded.agent_system_prompt.0, system);
            assert_eq!(loaded.reflect_prompt, reflection);
            let view = loaded.clone().into_tavern_request();
            if system.starts_with("  ") {
                assert_eq!(view.agent_system_prompt.0, system);
                assert_eq!(view.reflect_prompt, reflection);
            } else {
                assert_eq!(view.agent_system_prompt.0, default_roleplay_agent_prompt());
                if reflection.is_empty() {
                    assert_eq!(view.reflect_prompt, "");
                } else {
                    assert_eq!(view.reflect_prompt, default_reflect_prompt());
                }
            }
            loaded.save(&dir).unwrap();
        }
    }
}

#[test]
fn literary_bundle_switch_skeleton() {
    let cfg = test_cfg();
    let dir = tmp_dir("literary-bundle-skeleton");
    let mut legacy = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
    let obj = legacy.as_object_mut().unwrap();
    obj.remove("literary_bundle_enabled");
    obj.remove("task_literary_bundle_enabled");
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&legacy).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir, &cfg);
    assert!(!loaded.literary_bundle_enabled, "旧配置缺省应为关(false)");
    let mut s = RuntimeSettings::from_config(&cfg);
    s.literary_bundle_enabled = true;
    s.rehydrate_default_roleplay_prompt();
    assert_eq!(
        s.agent_system_prompt.0,
        default_literary_roleplay_agent_prompt()
    );
    s.save(&dir).unwrap();
    let loaded = RuntimeSettings::load(&dir, &cfg);
    assert!(loaded.literary_bundle_enabled);
    assert_eq!(loaded.agent_system_prompt, s.agent_system_prompt);
}

#[test]
fn literary_default_prompts_text_constraints_and_priority() {
    // ① 宏占位符齐全 + 增强段存在 + 现行词为逐字节前缀
    let rp_lit = default_literary_roleplay_agent_prompt();
    for ph in [
        "{{char}}",
        "{{character_description}}",
        "{{personality}}",
        "{{scenario}}",
        "{{world_info}}",
        "{{mes_example_block}}",
    ] {
        assert!(rp_lit.contains(ph), "文学增强版必须保留占位符 {ph}");
    }
    assert!(rp_lit.contains("【文学增强纪律】"), "应含增强段标题");
    assert!(
        rp_lit.starts_with(&default_roleplay_agent_prompt()),
        "文学增强版 = 现行缺省词前缀 + 增强段"
    );
    let cfg = test_cfg();
    // ⑤ load 空值回填走唯一判据入口(存量缺省路径)
    let dir = tmp_dir("literary-default-backfill");
    let mut v = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
    {
        let obj = v.as_object_mut().unwrap();
        obj.insert("agent_system_prompt".into(), serde_json::json!(""));
        obj.insert("literary_bundle_enabled".into(), serde_json::json!(true));
    }
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&v).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir, &cfg);
    assert_eq!(loaded.agent_system_prompt.0, "");
    let loaded = loaded.into_tavern_request();
    assert_eq!(
        loaded.agent_system_prompt.0,
        default_roleplay_agent_prompt(),
        "本次请求使用普通内置模板，忽略归档文风开关"
    );

    // 对照:同一份配置开关关 → 现行版逐字(开关关逐字等同的回归钉子)
    v.as_object_mut()
        .unwrap()
        .insert("literary_bundle_enabled".into(), serde_json::json!(false));
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&v).unwrap(),
    )
    .unwrap();
    let loaded2 = RuntimeSettings::load(&dir, &cfg);
    assert_eq!(loaded2.agent_system_prompt.0, "");
    let loaded2 = loaded2.into_tavern_request();
    assert_eq!(
        loaded2.agent_system_prompt.0,
        default_roleplay_agent_prompt(),
        "开关关 → 回填现行缺省词(逐字不变)"
    );
}

/// 说明头随内容走(遗留 L32):内置默认角色扮演模板不再字面写「世界书(当前已命中的设定,…):」
/// 那句——该头由引擎在 `{{world_info}}` 展开处拥有,无常驻条目时不会留下句下空转的强制语气句。
/// 占位符本身必须保留(常驻条目仍靠它注入)。
#[test]
fn roleplay_default_prompt_does_not_write_world_header_line() {
    let p = default_roleplay_agent_prompt();
    assert!(
        !p.contains("世界书(当前已命中的设定"),
        "默认模板不应再字面写常驻说明头: {p}"
    );
    assert!(p.contains("{{world_info}}"), "占位符必须保留");
    assert!(
        !default_literary_roleplay_agent_prompt().contains("世界书(当前已命中的设定"),
        "文学增强版由默认版拼接而来,同样不得含该句"
    );
}

/// CARD-1:默认词必须真正携带角色卡 `description` 与 `mes_example`,不能只在兜底模板里有。
/// 这两个字段是导入卡最常放主设定的位置;缺失时模型几乎看不到人设/口吻示例。
#[test]
fn roleplay_default_prompt_includes_card_fields() {
    let prompt = default_roleplay_agent_prompt();
    for ph in [
        "{{character_description}}",
        "{{personality}}",
        "{{scenario}}",
        "{{world_info}}",
        "{{mes_example_block}}",
    ] {
        assert!(prompt.contains(ph), "默认词缺占位符 {ph}: {prompt}");
    }
    assert!(
        prompt.contains("Match dialogue voice from examples without repeating them verbatim"),
        "规则 4 应保留「贴近对话示例、不得复述」约束: {prompt}"
    );
    assert!(
        prompt.contains("Never speak, decide, or dictate inner thoughts"),
        "默认词应保留代答禁令: {prompt}"
    );
    assert!(
        default_literary_roleplay_agent_prompt().starts_with(&prompt),
        "文学版必须以现行默认词为逐字节前缀"
    );
}

/// 存量迁移(遗留 L32 配套):load 期逐字等于**旧**内置默认(或其文学版)者视为未自定义,
/// 重物化为现行默认——否则旧串里那句字面头会与引擎新头同屏成双头,而这批用户从未自定义过文本。
/// 追加过内容的自定义文本必须逐字保留(不得被迁移覆盖);空串走既有回填分支,本迁移不动。
#[test]
fn legacy_roleplay_default_resolves_only_in_request() {
    let cfg = test_cfg();

    // 分支一:逐字旧默认(开关关)→ 现行默认
    let dir_plain = tmp_dir("rp-prompt-legacy-plain");
    let mut j = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
    j["agent_system_prompt"] = serde_json::Value::from(LEGACY_ROLEPLAY_AGENT_PROMPT_V1);
    j["literary_bundle_enabled"] = serde_json::Value::from(false);
    std::fs::write(
        dir_plain.join("settings.json"),
        serde_json::to_string_pretty(&j).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir_plain, &cfg);
    assert_eq!(loaded.agent_system_prompt.0, j["agent_system_prompt"]);
    let loaded = loaded.into_tavern_request();
    assert_eq!(
        loaded.agent_system_prompt.0,
        default_roleplay_agent_prompt(),
        "逐字旧默认应重物化为现行默认"
    );

    // 分支二:逐字旧文学版出厂文本(旧默认 + 文学增强段)+ 开关开 → 现行文学版默认
    let dir_lit = tmp_dir("rp-prompt-legacy-literary");
    let legacy_literary = format!(
        "{}\n\n{}",
        LEGACY_ROLEPLAY_AGENT_PROMPT_V1, LEGACY_LITERARY_RP_ENHANCEMENT_V1
    );
    let mut j = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
    j["agent_system_prompt"] = serde_json::Value::from(legacy_literary);
    j["literary_bundle_enabled"] = serde_json::Value::from(true);
    std::fs::write(
        dir_lit.join("settings.json"),
        serde_json::to_string_pretty(&j).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir_lit, &cfg);
    assert_eq!(loaded.agent_system_prompt.0, j["agent_system_prompt"]);
    let loaded = loaded.into_tavern_request();
    assert_eq!(
        loaded.agent_system_prompt.0,
        default_roleplay_agent_prompt(),
        "本次请求使用普通内置模板，忽略归档文风开关"
    );

    // 分支三:在旧默认上追加过内容 = 自定义,逐字保留
    let dir_custom = tmp_dir("rp-prompt-legacy-custom");
    let custom = format!("{LEGACY_ROLEPLAY_AGENT_PROMPT_V1}\n我的追加规则");
    let mut j = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
    j["agent_system_prompt"] = serde_json::Value::from(custom.clone());
    std::fs::write(
        dir_custom.join("settings.json"),
        serde_json::to_string_pretty(&j).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir_custom, &cfg);
    assert_eq!(loaded.agent_system_prompt.0, j["agent_system_prompt"]);
    let loaded = loaded.into_tavern_request();
    assert_eq!(
        loaded.agent_system_prompt.0, custom,
        "自定义文本(哪怕以旧默认为前缀)不得被迁移覆盖"
    );

    // 分支四:POV-1 之前的 v2 默认词(开关关)→ CARD-1 现行默认
    let dir_v2 = tmp_dir("rp-prompt-legacy-v2");
    let mut j = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
    j["agent_system_prompt"] = serde_json::Value::from(LEGACY_ROLEPLAY_AGENT_PROMPT_V2);
    j["literary_bundle_enabled"] = serde_json::Value::from(false);
    std::fs::write(
        dir_v2.join("settings.json"),
        serde_json::to_string_pretty(&j).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir_v2, &cfg);
    assert_eq!(loaded.agent_system_prompt.0, j["agent_system_prompt"]);
    let loaded = loaded.into_tavern_request();
    assert_eq!(
        loaded.agent_system_prompt.0,
        default_roleplay_agent_prompt(),
        "v2 默认词应迁移为 CARD-1 新默认"
    );

    // 分支五:v2 + 现行文学增强段(开关开)→ CARD-1 文学默认
    let dir_v2_lit = tmp_dir("rp-prompt-legacy-v2-lit");
    let v2_lit = format!(
        "{}\n\n{}",
        LEGACY_ROLEPLAY_AGENT_PROMPT_V2, LITERARY_RP_ENHANCEMENT
    );
    let mut j = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
    j["agent_system_prompt"] = serde_json::Value::from(v2_lit);
    j["literary_bundle_enabled"] = serde_json::Value::from(true);
    std::fs::write(
        dir_v2_lit.join("settings.json"),
        serde_json::to_string_pretty(&j).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir_v2_lit, &cfg);
    assert_eq!(loaded.agent_system_prompt.0, j["agent_system_prompt"]);
    let loaded = loaded.into_tavern_request();
    assert_eq!(
        loaded.agent_system_prompt.0,
        default_roleplay_agent_prompt(),
        "本次请求使用普通内置模板，忽略归档文风开关"
    );

    // 分支六:v2 + 旧文学增强段(更早的文学包出厂文本)→ 同样迁移
    let dir_v2_old_lit = tmp_dir("rp-prompt-legacy-v2-old-lit");
    let v2_old_lit = format!(
        "{}\n\n{}",
        LEGACY_ROLEPLAY_AGENT_PROMPT_V2, LEGACY_LITERARY_RP_ENHANCEMENT_V1
    );
    let mut j = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
    j["agent_system_prompt"] = serde_json::Value::from(v2_old_lit);
    j["literary_bundle_enabled"] = serde_json::Value::from(true);
    std::fs::write(
        dir_v2_old_lit.join("settings.json"),
        serde_json::to_string_pretty(&j).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir_v2_old_lit, &cfg);
    assert_eq!(loaded.agent_system_prompt.0, j["agent_system_prompt"]);
    let loaded = loaded.into_tavern_request();
    assert_eq!(
        loaded.agent_system_prompt.0,
        default_roleplay_agent_prompt(),
        "本次请求使用普通内置模板，忽略归档文风开关"
    );
}

/// 新装(含 Android 首装)角色扮演默认提示词不再为空:from_config 直接物化 Win 端正用版,
/// 且必须保留四个宏占位符(宏系统按角色展开;与任务默认词「不得含 {{char}}」相反)。
#[test]
fn roleplay_default_prompt_is_materialized_on_new_install() {
    let cfg = test_cfg();
    let s = RuntimeSettings::from_config(&cfg);
    let p = &s.agent_system_prompt.0;
    assert!(
        !p.trim().is_empty(),
        "新装默认提示词不得为空(Android 首装同源)"
    );
    for ph in [
        "{{char}}",
        "{{personality}}",
        "{{scenario}}",
        "{{world_info}}",
    ] {
        assert!(p.contains(ph), "默认词必须保留占位符 {ph} 供宏系统展开");
    }
    // 与引擎内置兜底模板同源的标志性段落,便于维护者识别两份文本的对应关系
    for seg in [
        "Collaborative Fiction Studio",
        "[Studio Craft & Direction]",
        "Simplified Chinese",
        "Player Boundary",
        "Grounded Prose Hygiene",
    ] {
        assert!(p.contains(seg), "默认词应含段落 {seg}");
    }
    // v3 旧默认也必须能无感升级到 v4 新默认
    let mut legacy_v3 = s.clone();
    legacy_v3.agent_system_prompt =
        RoleplayPromptConfig(LEGACY_ROLEPLAY_AGENT_PROMPT_V3.to_string());
    legacy_v3.rehydrate_default_roleplay_prompt();
    assert_eq!(
        legacy_v3.agent_system_prompt.0,
        default_roleplay_agent_prompt(),
        "v3 存量默认词应自动升级到 v4 现代导演基线"
    );
}

/// 已存在 settings.json 且该字段为空(此前安装/用户显式清空后未改)→ load 物化内置默认;
/// 用户已保存的非空文本不得被覆盖(文件值优先)。
#[test]
fn request_resolves_empty_roleplay_prompt_and_keeps_custom_text() {
    let cfg = test_cfg();

    // 分支一:空串 → 回填内置默认
    let dir_empty = tmp_dir("rp-prompt-backfill");
    let mut empty = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
    empty["agent_system_prompt"] = serde_json::Value::from("");
    std::fs::write(
        dir_empty.join("settings.json"),
        serde_json::to_string_pretty(&empty).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir_empty, &cfg);
    assert_eq!(loaded.agent_system_prompt.0, "");
    let loaded = loaded.into_tavern_request();
    assert_eq!(
        loaded.agent_system_prompt.0,
        default_roleplay_agent_prompt(),
        "空值应回填内置默认(与首装一致)"
    );

    // 分支二:用户自定义非空文本 → 原样保留,不得被默认词覆盖
    let dir_custom = tmp_dir("rp-prompt-custom");
    let mut custom = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
    custom["agent_system_prompt"] = serde_json::Value::from("CUSTOM-RP-MARK 用户自己的提示词");
    std::fs::write(
        dir_custom.join("settings.json"),
        serde_json::to_string_pretty(&custom).unwrap(),
    )
    .unwrap();
    let loaded_custom = RuntimeSettings::load(&dir_custom, &cfg);
    assert_eq!(
        loaded_custom.agent_system_prompt.0, "CUSTOM-RP-MARK 用户自己的提示词",
        "用户非空文本优先,回填不得覆盖"
    );
}

/// 反思提示词文学变体与判定协议(LIT-4,2026-10-06;RPFLOW-1 随默认词改版同步):
/// ① 判据入口两态:开关关 → 逐字等于现行版;开关开 → 现行文本为逐字节前缀 + 追加检查项;
/// ② 判定协议不破:判定标记与「不把修改写进正文」纪律逐字保留(反思解析侧既有断言依赖)。
#[test]
fn literary_reflect_prompt_variant_and_protocol() {
    let cfg = test_cfg();
    let mut s = RuntimeSettings::from_config(&cfg);

    assert_eq!(
        s.reflect_default_prompt(),
        default_reflect_prompt(),
        "开关关 → 反思缺省词逐字等于现行版"
    );

    s.literary_bundle_enabled = true;
    let lit = s.reflect_default_prompt();
    assert!(
        lit.starts_with(&default_reflect_prompt()),
        "文学版 = 现行反思提示词前缀 + 追加检查项(开关关逐字等同由前缀保证)"
    );
    for item in ["文风漂移", "复读", "代答", "时间线矛盾"] {
        assert!(lit.contains(item), "文学版应含追加检查项:{item}");
    }
    // ② 协议与纪律逐字保留(RPFLOW-1 改版后的判定协议;解析侧只认标记行)
    for seg in [
        "判定词只能单独成行(PASS / 通过 / FAIL / 不通过)",
        "不要整段重写,也不要直接删词",
        "不要把修改过程或审查意见写进正文",
    ] {
        assert!(lit.contains(seg), "文学版不得改动判定协议:{seg}");
    }
    // ③ 追加段末尾的协议重申必须与现行版**同口径**(2026-10-09 修复批次):
    // 旧句「只判定不重写」与现行版「优先用工具做最小必要的定点修改」正面矛盾,
    // 而该句位于 system 末尾(注意力最强位)——文学包用户每轮反思都吃这两句互斥纪律。
    assert!(
        !lit.contains("只判定不重写"),
        "追加段不得再出现旧版「只判定不重写」纪律(与现行版的工具定点修改纪律冲突)"
    );
    assert!(
        lit.trim_end()
            .ends_with("判定词单独成行输出 PASS / 通过 / FAIL / 不通过,不达标时用一句话指出主要问题(可用上述新增标签)。"),
        "追加检查项后应以协议重申收尾,防稀释「输出协议在末尾」的注意力位置"
    );
}

/// 反思提示词「未自定义」判据 = **逐字等于内置默认文本**(LIT-4)。
///
/// 该字段的**空串是「显式关闭反思、回退机械规则」的有效值**(见 `api/settings.rs` 同名注释),
/// 故不能照抄 `agent_system_prompt` 的「空串即未自定义」回填——此处逐字比对两个内置版本:
/// ① 存量默认文本 + 开关开 → 重物化为文学版;② + 开关关 → 逐字仍是现行版;
/// ③ 存量文学版文本 + 开关关 → 回落现行版;④ 自定义文本 / 空串 → 两侧都不动。
#[test]
fn request_resolves_reflect_prompt_only_when_verbatim_builtin() {
    let cfg = test_cfg();
    let write = |dir: &std::path::Path, prompt: &str, on: bool| {
        let mut v = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
        let obj = v.as_object_mut().unwrap();
        obj.insert("reflect_prompt".into(), serde_json::json!(prompt));
        obj.insert("literary_bundle_enabled".into(), serde_json::json!(on));
        std::fs::write(
            dir.join("settings.json"),
            serde_json::to_string_pretty(&v).unwrap(),
        )
        .unwrap();
        let stored = RuntimeSettings::load(dir, &cfg);
        assert_eq!(stored.reflect_prompt, prompt);
        stored.into_tavern_request()
    };

    // ① 存量默认文本 + 开关开 → 重物化为文学版
    let dir = tmp_dir("reflect-lit-rehydrate");
    let got = write(&dir, &default_reflect_prompt(), true);
    assert_eq!(
        got.reflect_prompt,
        default_reflect_prompt(),
        "本次请求使用普通内置模板，忽略归档文风开关"
    );
    // ② 存量默认文本 + 开关关 → 逐字不变(回归钉子)
    let got = write(&dir, &default_reflect_prompt(), false);
    assert_eq!(
        got.reflect_prompt,
        default_reflect_prompt(),
        "开关关 → 逐字等同现行版"
    );
    // ③ 存量文学版文本 + 开关关 → 回落现行版(关包不得留在文学文本上)
    let got = write(&dir, &default_literary_reflect_prompt(), false);
    assert_eq!(
        got.reflect_prompt,
        default_reflect_prompt(),
        "关包应回落现行版"
    );
    // ④ 自定义文本 / 空串:两侧都不动
    let got = write(&dir, "CUSTOM-REFLECT-MARK 我的判定词", true);
    assert_eq!(
        got.reflect_prompt, "CUSTOM-REFLECT-MARK 我的判定词",
        "自定义文本不得被覆盖"
    );
    let got = write(&dir, "", true);
    assert_eq!(got.reflect_prompt, "", "空串 = 显式关闭反思,不得回填");
}

/// RPFLOW-1 + 2026-10-09 修复批次:旧版默认反思提示词(v1,或 v1/RPFLOW-1 窗口期
/// 与旧文学增强段拼成的文学版)迁移——存量 settings.json 里逐字等于这些历史文本者,
/// 升级后自动重物化为当前默认(否则存量安装永远停留在「只判定不重写」的旧文本上,
/// 新流程的批判修改纪律只对新装生效);自定义逐字优先。
#[test]
fn request_resolves_legacy_reflect_prompt_without_migrating_storage() {
    let cfg = test_cfg();
    let write = |dir: &std::path::Path, prompt: &str, on: bool| {
        let mut v = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
        let obj = v.as_object_mut().unwrap();
        obj.insert("reflect_prompt".into(), serde_json::json!(prompt));
        obj.insert("literary_bundle_enabled".into(), serde_json::json!(on));
        std::fs::write(
            dir.join("settings.json"),
            serde_json::to_string_pretty(&v).unwrap(),
        )
        .unwrap();
        let stored = RuntimeSettings::load(dir, &cfg);
        assert_eq!(stored.reflect_prompt, prompt);
        stored.into_tavern_request()
    };
    let dir = tmp_dir("reflect-legacy-migrate");
    // ① 旧版默认 + 开关关 → 迁到新版默认
    let got = write(&dir, LEGACY_REFLECT_PROMPT_V1, false);
    assert_eq!(
        got.reflect_prompt,
        default_reflect_prompt(),
        "旧版默认应迁移为新版默认"
    );
    // ② 旧版文学版(v1 默认词 + v1 文学增强段)+ 开关开 → 迁到新版文学默认
    let legacy_lit = format!(
        "{}\n\n{}",
        LEGACY_REFLECT_PROMPT_V1, LEGACY_LITERARY_REFLECT_ENHANCEMENT_V1
    );
    let got = write(&dir, &legacy_lit, true);
    assert_eq!(
        got.reflect_prompt,
        default_reflect_prompt(),
        "本次请求使用普通内置模板，忽略归档文风开关"
    );
    // ③ RPFLOW-1 窗口的文学版(v2 默认词 + v1 文学增强段)+ 开关开 → 同样重物化
    // (2026-10-09 修复批次:该组合的末尾是旧句「只判定不重写」,不迁移就永久自相矛盾)
    let rpflow1_lit = format!(
        "{}\n\n{}",
        LEGACY_REFLECT_PROMPT_V2, LEGACY_LITERARY_REFLECT_ENHANCEMENT_V1
    );
    let got = write(&dir, &rpflow1_lit, true);
    assert_eq!(
        got.reflect_prompt,
        default_reflect_prompt(),
        "本次请求使用普通内置模板，忽略归档文风开关"
    );
    // ④ POV-1 之前的 v2 默认词(开关关) → 迁移到新默认
    let got = write(&dir, LEGACY_REFLECT_PROMPT_V2, false);
    assert_eq!(
        got.reflect_prompt,
        default_reflect_prompt(),
        "v2 默认词应迁移为 POV-1 新默认"
    );
    // ⑤ POV-1 之前的文学版(v2 默认词 + 现行文学增强段)+ 开关开 → 迁移
    let v2_lit = format!(
        "{}\n\n{}",
        LEGACY_REFLECT_PROMPT_V2, LITERARY_REFLECT_ENHANCEMENT
    );
    let got = write(&dir, &v2_lit, true);
    assert_eq!(
        got.reflect_prompt,
        default_reflect_prompt(),
        "本次请求使用普通内置模板，忽略归档文风开关"
    );
    // ⑥ 自定义文本 → 逐字优先,不迁移
    let got = write(&dir, "CUSTOM-LEGACY-CHECK", true);
    assert_eq!(
        got.reflect_prompt, "CUSTOM-LEGACY-CHECK",
        "自定义文本不得被迁移覆盖"
    );
}

/// POV-1:默认反思词不得再要求「未指定时默认角色视角」——反思模型必须服从本轮锚定。
#[test]
fn default_reflect_prompt_uses_pov_anchor_as_judgement_basis() {
    let prompt = default_reflect_prompt();
    assert!(
        prompt.contains("遵守本轮【人称锚定】与本轮写作要求"),
        "默认反思词应把锚定作为判定基准: {prompt}"
    );
    assert!(
        !prompt.contains("未指定时默认角色视角"),
        "旧口径会让反思把正文改回第一人称: {prompt}"
    );
}

/// POV-1:文学常量不得再把「与上文一致」写成无条件的粘性锚点——
/// 上文人称一旦漂移,后续每轮都会「与上文一致」;三处视角句必须让位给系统锚定。
#[test]
fn literary_constants_defer_to_pov_anchor() {
    assert!(
        LITERARY_TAIL.contains("以本轮系统提示词的人称锚定为起点"),
        "LITERARY_TAIL: {LITERARY_TAIL}"
    );
    assert!(
        LITERARY_NOTE.contains("若与本轮系统提示词的人称锚定冲突,以锚定为准"),
        "LITERARY_NOTE: {LITERARY_NOTE}"
    );
    for (name, style) in [
        ("plain", LITERARY_STYLE_PLAIN),
        ("classical", LITERARY_STYLE_CLASSICAL),
        ("lightnovel", LITERARY_STYLE_LIGHTNOVEL),
        ("hardboiled", LITERARY_STYLE_HARDBOILED),
    ] {
        assert!(
            style.contains("以系统锚定为准"),
            "文风预设 {name} 应让位给系统锚定: {style}"
        );
    }
}

/// RPFLOW-2:剧情推演词条同步两档开关——默认值(角色档 false / 全局档 false，防污染角色卡内嵌世界书)与落盘往返。
#[test]
fn worldbook_sync_switches_defaults_and_roundtrip() {
    let cfg = test_cfg();
    let s = RuntimeSettings::from_config(&cfg);
    assert!(
        !s.worldbook_sync_character_enabled,
        "角色档默认关闭（防自动污染角色卡内嵌世界书）"
    );
    assert!(!s.worldbook_sync_global_enabled, "全局档默认关闭");
    // 往返:写入 true/true → 重载还原(缺字段回默认的路径由 serde default 保证)
    let dir = tmp_dir("worldbook-sync-roundtrip");
    let mut v = serde_json::to_value(&s).unwrap();
    let obj = v.as_object_mut().unwrap();
    obj.insert(
        "worldbook_sync_character_enabled".into(),
        serde_json::json!(true),
    );
    obj.insert(
        "worldbook_sync_global_enabled".into(),
        serde_json::json!(true),
    );
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&v).unwrap(),
    )
    .unwrap();
    let got = RuntimeSettings::load(&dir, &cfg);
    assert!(got.worldbook_sync_character_enabled, "开启角色档应还原");
    assert!(got.worldbook_sync_global_enabled, "打开全局档应还原");
}

/// 文风预设判据与选择型字段归一化(LIT-6,2026-10-06):
/// ① 新装默认:两个选择型字段为空(不注入 / 不改变),快照为 None;
/// ② 判据入口三态:开关关 → None(即使选了档);开关开 + 空 → None;开关开 + 命中档 → Some(档文本);
/// ③ 合法性判据:空与四档键合法、其余非法(API 校验与 load 归一化**共用同一判据**);
/// ④ load 归一化:存量未知取值清空、合法值原样保留。
#[test]
fn literary_style_preset_judgement_and_load_normalization() {
    let cfg = test_cfg();
    let mut s = RuntimeSettings::from_config(&cfg);

    // ① 新装默认
    assert_eq!(s.literary_style_preset, "");
    assert_eq!(s.literary_recommend_preset, "");
    assert!(s.literary_recommend_snapshot.is_none());

    // ② 判据入口三态
    s.literary_style_preset = "plain".into();
    assert!(s.literary_style_note().is_none(), "开关关 → 不注入");
    s.literary_bundle_enabled = true;
    s.literary_style_preset = String::new();
    assert!(s.literary_style_note().is_none(), "空 = 不注入");
    s.literary_style_preset = "hardboiled".into();
    let text = s.literary_style_note().expect("命中档应注入");
    assert!(text.contains("悬疑冷硬"), "应取到「悬疑冷硬」档:{text}");
    assert!(
        text.contains("忌讳"),
        "档文本应含忌讳条(可编辑常量的一部分)"
    );

    // ③ 合法性判据
    for ok in ["", "plain", "classical", "lightnovel", "hardboiled"] {
        assert!(is_valid_literary_style_preset(ok), "{ok} 应合法");
    }
    for bad in ["noir", "PLAIN", " plain", "plain "] {
        assert!(!is_valid_literary_style_preset(bad), "{bad:?} 应非法");
    }

    // ④ load 归一化
    let dir = tmp_dir("lit-style-normalize");
    let cfg2 = test_cfg();
    let mut v = serde_json::to_value(RuntimeSettings::from_config(&cfg2)).unwrap();
    v.as_object_mut()
        .unwrap()
        .insert("literary_style_preset".into(), serde_json::json!("noir"));
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&v).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir, &cfg2);
    assert_eq!(loaded.literary_style_preset, "", "存量未知档应归一化为空串");

    v.as_object_mut().unwrap().insert(
        "literary_style_preset".into(),
        serde_json::json!("classical"),
    );
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&v).unwrap(),
    )
    .unwrap();
    let loaded2 = RuntimeSettings::load(&dir, &cfg2);
    assert_eq!(
        loaded2.literary_style_preset, "classical",
        "合法值必须原样保留"
    );
}

/// 推荐档数值与合法性(LIT-7):两档取值固定、且全部落在 `secret.rs` 的既有钳制区间内
/// (不新增校验口径);空与两档键合法、其余非法;load 归一化同款。
#[test]
fn literary_recommend_preset_values_and_validation() {
    let medium = literary_recommend_values("medium").expect("中篇档应在清单里");
    assert_eq!(
        (
            medium.compaction_mode,
            medium.compaction_threshold,
            medium.compaction_keep_recent
        ),
        ("auto", 0.75, 6)
    );
    let long = literary_recommend_values("long").expect("长篇档应在清单里");
    assert_eq!(
        (
            long.compaction_mode,
            long.compaction_threshold,
            long.compaction_keep_recent
        ),
        ("auto", 0.7, 8)
    );
    for k in ["medium", "long"] {
        let v = literary_recommend_values(k).unwrap();
        assert!(
            matches!(v.compaction_mode, "off" | "manual" | "auto"),
            "{k} 的压缩模式取值非法"
        );
        assert!(
            (0.5..=0.95).contains(&v.compaction_threshold),
            "{k} 阈值越界"
        );
        assert!(
            (2..=200).contains(&v.compaction_keep_recent),
            "{k} 保留条数越界"
        );
    }
    assert!(literary_recommend_values("").is_none(), "空键不是档");
    assert!(is_valid_literary_recommend_preset(""));
    assert!(is_valid_literary_recommend_preset("long"));
    assert!(!is_valid_literary_recommend_preset("epic"));

    // load 归一化:存量未知档清空(合法值与空串见上)
    let dir = tmp_dir("lit-recommend-normalize");
    let cfg = test_cfg();
    let mut v = serde_json::to_value(RuntimeSettings::from_config(&cfg)).unwrap();
    v.as_object_mut().unwrap().insert(
        "literary_recommend_preset".into(),
        serde_json::json!("epic"),
    );
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&v).unwrap(),
    )
    .unwrap();
    let loaded = RuntimeSettings::load(&dir, &cfg);
    assert_eq!(
        loaded.literary_recommend_preset, "",
        "存量未知档应归一化为空串"
    );
}
