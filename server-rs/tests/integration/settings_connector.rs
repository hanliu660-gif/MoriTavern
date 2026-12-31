// 连接器切换测试(独立进程/独立 app 实例,不影响 api_integration.rs 的共享 mock app):
// mock 连接器下保存 API 设置(Base URL / Key)→ 自动切换到 openai-compatible,用户配置立即生效。
use crate::common;
use axum::http::StatusCode;
use common::{send_json, test_app, test_lock};
use mori_server::services::settings_service::{
    default_literary_reflect_prompt, default_reflect_prompt,
};
use serde_json::{json, Value};

#[tokio::test]
async fn mock_auto_switches_to_openai_on_save() {
    let _guard = test_lock().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let mock_provider = axum::Router::new().route(
        "/v1/models",
        axum::routing::get(|| async {
            axum::Json(json!({ "data": [{ "id": "local-test-model" }] }))
        }),
    );
    tokio::spawn(async move { axum::serve(listener, mock_provider).await.unwrap() });
    let app = test_app();

    // 初始:mock 连接器
    let (_, info0) = send_json(app, "GET", "/api/settings/info", json!({})).await;
    assert_eq!(info0["connector"], json!("mock"));

    // GET /api/settings:返回脱敏 Key,不含明文
    let (status, s) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert!(s["openai_base_url"].is_string());
    assert!(s["api_key_masked"].is_string());
    assert!(s["has_api_key"].is_boolean());
    assert!(s["model"].is_string());
    assert!(s["default_temperature"].is_number());
    assert!(s["default_top_p"].is_number());
    assert!(s["default_max_tokens"].is_number());
    assert!(s["max_context_tokens"].is_number());

    // 部分字段更新:默认参数(不触发连接器切换)
    let (status, r) = send_json(
        app,
        "PUT",
        "/api/settings",
        json!({
            "default_top_p": 0.7,
            "max_context_tokens": 65536,
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "更新设置失败: {r}");
    assert_eq!(r["settings"]["default_top_p"], json!(0.7));
    assert_eq!(r["settings"]["max_context_tokens"], json!(65536));
    // 非法值统一 400:此前 default_top_p / default_temperature / 枚举字段是静默忽略,
    // 前端收到 200 会误以为设置已生效;现与严格字段同口径(整批拒绝、不半提交)。
    let invalid_cases = [
        (json!({ "default_top_p": 5.0 }), "default_top_p"),
        (json!({ "default_temperature": 3.0 }), "default_temperature"),
        (json!({ "mvu_vars_position": "bogus" }), "mvu_vars_position"),
        (json!({ "preset_tail_role": "system" }), "preset_tail_role"),
        (
            json!({ "reflect_advice_role": "system" }),
            "reflect_advice_role",
        ),
        // C-2B 收口:此前「静默忽略仍返回 200」的 6 个字段,现与其它严格字段同口径
        (json!({ "compaction_mode": "always" }), "compaction_mode"),
        (
            json!({ "compaction_keep_recent": 1 }),
            "compaction_keep_recent",
        ),
        (
            json!({ "compaction_snip_bytes": 1_048_577 }),
            "compaction_snip_bytes",
        ),
        (json!({ "memory_inject_limit": 51 }), "memory_inject_limit"),
        (
            json!({ "memory_inject_char_budget": 20_001 }),
            "memory_inject_char_budget",
        ),
        (
            json!({ "memory_max_entries": 10_001 }),
            "memory_max_entries",
        ),
    ];
    for (body, field) in invalid_cases {
        let (status, r) = send_json(app, "PUT", "/api/settings", body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{field} 非法值应 400: {r}");
        assert!(
            r["error"].as_str().unwrap_or_default().contains(field),
            "{field} 错误文案应点名字段: {r}"
        );
    }
    let (_, after_invalid_values) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(after_invalid_values["default_top_p"], json!(0.7));

    // 任一严格字段非法时整批拒绝,前面的合法字段也不得半提交。
    let (invalid_status, invalid) = send_json(
        app,
        "PUT",
        "/api/settings",
        json!({ "default_top_p": 0.4, "max_tool_rounds": 0 }),
    )
    .await;
    assert_eq!(invalid_status, StatusCode::BAD_REQUEST);
    assert!(invalid["error"]
        .as_str()
        .unwrap()
        .contains("max_tool_rounds"));
    let (_, after_invalid) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(after_invalid["default_top_p"], json!(0.7));

    // 本次 5 个字段自身也参与整批原子性:合法 default_top_p 不得随非法枚举半提交
    // (上面的混合批用的是 max_tool_rounds,不能直接证明这 5 个字段的校验发生在落盘前)。
    let (invalid_status, invalid) = send_json(
        app,
        "PUT",
        "/api/settings",
        json!({ "default_top_p": 0.4, "preset_tail_role": "system" }),
    )
    .await;
    assert_eq!(invalid_status, StatusCode::BAD_REQUEST);
    assert!(invalid["error"]
        .as_str()
        .unwrap()
        .contains("preset_tail_role"));
    let (_, after_invalid_enum) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(after_invalid_enum["default_top_p"], json!(0.7));

    // C-2B 收口的字段同样发生在落盘前:合法 default_top_p 不得随越界记忆上限半提交
    let (invalid_status, invalid) = send_json(
        app,
        "PUT",
        "/api/settings",
        json!({ "default_top_p": 0.4, "memory_inject_limit": 51 }),
    )
    .await;
    assert_eq!(invalid_status, StatusCode::BAD_REQUEST);
    assert!(invalid["error"]
        .as_str()
        .unwrap()
        .contains("memory_inject_limit"));
    let (_, after_invalid_memory) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(after_invalid_memory["default_top_p"], json!(0.7));

    // 保存 API 地址 + Key + 模型 → 自动切换到 openai-compatible,配置生效
    let (status, r) = send_json(
        app,
        "PUT",
        "/api/settings",
        json!({
            "openai_base_url": format!("http://{address}/v1"),
            "openai_api_key": "sk-test-123456",
            "model": "deepseek-chat",
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "保存失败: {r}");
    assert_eq!(r["ok"], json!(true));
    assert_eq!(
        r["settings"]["openai_base_url"],
        json!(format!("http://{address}/v1"))
    );
    assert_eq!(r["settings"]["model"], json!("deepseek-chat"));
    assert_eq!(r["settings"]["has_api_key"], json!(true));
    // Key 已脱敏,不含明文
    assert_eq!(r["settings"]["api_key_masked"], json!("****3456"));
    assert!(!r["settings"]["api_key_masked"]
        .as_str()
        .unwrap()
        .contains("sk-test"));

    // 连接器已切换为 openai-compatible
    let (_, info) = send_json(app, "GET", "/api/settings/info", json!({})).await;
    assert_eq!(info["connector"], json!("openai-compatible"));

    // 从 API 加载模型列表接口(新连接器下调用可用;离线时回退当前模型)
    let (status, rm) = send_json(app, "POST", "/api/settings/refresh-models", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(rm["ok"], json!(true));
    assert!(rm["models"].is_array());

    // 连接测试(无真实网络,Key 已配置即返回 ok)
    let (_, conn) = send_json(app, "POST", "/api/settings/connect", json!({})).await;
    assert_eq!(conn["ok"], json!(true));
    assert_eq!(conn["endpoint_reachable"], json!(true));
    assert_eq!(conn["authenticated"], json!(true));
    assert_eq!(conn["fallback_used"], json!(false));
    assert_eq!(conn["http_status"], json!(200));

    // 持久化文件包含保存的配置(build_test_app 的进程级共享数据目录;只读断言,不建目录)
    let settings_path = std::env::temp_dir()
        .join(format!("kedai-test-{}", std::process::id()))
        .join("settings.json");
    let text = std::fs::read_to_string(&settings_path).expect("settings.json 应已持久化");
    assert!(text.contains(&format!("http://{address}/v1")));
    assert!(text.contains("deepseek-chat"));
    assert!(text.contains("65536"));
}

/// 仅酒馆预览可用。拒绝旧任务或未知目标时不可返回任何提示词。
#[tokio::test]
async fn prompt_preview_leaves_stored_tails_and_reflection_out() {
    let _guard = test_lock().await;
    let app = test_app();
    let (_, initial) = send_json(app, "GET", "/api/settings", json!({})).await;
    let (_, previous) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    let edit = json!({
        "agent_system_prompt": "测试模板",
        "reflect_prompt": "只在反思时检查",
        "reflect_advice_prompt": "仅停止重试后补充",
        "reflect_advice_role": "user",
        "preset_tail_prompt": "保留这句尾部提示",
        "preset_tail_role": "assistant"
    });
    let (status, saved) = send_json(app, "PUT", "/api/settings", edit.clone()).await;
    assert_eq!(status, StatusCode::OK);
    for (k, v) in edit.as_object().unwrap() {
        assert_eq!(&saved["settings"][k], v);
    }
    for mode in ["simple", "complex"] {
        common::seed_archived_prompts(json!({ "mode": mode, "simple": {}, "floors": [] }));
        let (status, preview) =
            send_json(app, "GET", "/api/settings/prompt-preview", json!({})).await;
        assert_eq!(status, StatusCode::OK);
        let layers = preview["layers"].as_array().unwrap();
        assert!(!layers.iter().any(|l| l["source"] == "preset_tail"));
        assert!(layers
            .iter()
            .any(|l| l["content"] == edit["agent_system_prompt"]));
        let (_, stored) = send_json(app, "GET", "/api/settings", json!({})).await;
        for (k, v) in edit.as_object().unwrap() {
            assert_eq!(&stored[k], v);
        }
        assert!(!layers
            .iter()
            .any(|l| l["source"] == "reflection" || l["source"] == "reflection_advice"));
        assert!(preview["note"].as_str().unwrap().contains("反思"));
    }
    let (_, _) = send_json(
        app,
        "PUT",
        "/api/settings",
        json!({ "preset_tail_prompt": "" }),
    )
    .await;
    let (_, cleared) = send_json(app, "GET", "/api/settings/prompt-preview", json!({})).await;
    assert!(!cleared["layers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l["source"] == "preset_tail"));
    let mut restore = json!({});
    for k in edit.as_object().unwrap().keys() {
        restore[k] = initial[k].clone();
    }
    let _ = send_json(app, "PUT", "/api/settings", restore).await;
    common::seed_archived_prompts(json!(previous["config"]));
}

#[tokio::test]
async fn prompt_preview_honors_character_st_binding_and_persona_without_global_tail() {
    let _guard = test_lock().await;
    let app = test_app();
    let (_, initial) = send_json(app, "GET", "/api/settings", json!({})).await;
    let (_, previous) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    let (_, old_persona) = send_json(app, "GET", "/api/user-persona", json!({})).await;
    let (_, chars) = send_json(app, "GET", "/api/characters", json!({})).await;
    let cid = chars
        .as_array()
        .or_else(|| chars["characters"].as_array())
        .unwrap()[0]["id"]
        .as_str()
        .unwrap();
    let (_, session) = send_json(
        app,
        "POST",
        "/api/chat/sessions",
        json!({ "character_id": cid }),
    )
    .await;
    let sid = session["id"].as_str().unwrap();
    let bind = format!("/api/presets/character-binding/{cid}");
    let (_, previous_presets) = send_json(app, "GET", "/api/presets", json!({})).await;
    let edit = json!({
        "agent_system_prompt": "无世界书占位",
        "preset_tail_prompt": "全局测试尾部",
        "reflect_advice_prompt": "仅条件触发",
        "literary_bundle_enabled": true,
        "literary_style_preset": "classical"
    });
    assert_eq!(
        send_json(app, "PUT", "/api/settings", edit.clone()).await.0,
        StatusCode::OK
    );
    let (status, _) = send_json(
        app,
        "PUT",
        "/api/user-persona",
        json!({
            "config": {
                "enabled": true,
                "personas": [
                    {"id":"base","name":"全局","description":"全局面具的正文"},
                    {"id":"role","name":"专属","description":"仅用于专属面具的正文"}
                ],
                "default_persona_id":"base",
                "character_bindings":{ (cid): "role" }
            }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, imported) = send_json(app, "POST", "/api/presets/import", json!({
        "name":"预览专属预设",
        "prompts":[
            {"identifier":"main","name":"专属主词","role":"system","content":"专属预设的开头"},
            {"identifier":"personaDescription","name":"面具","role":"system","marker":true,"content":""}
        ],
        "prompt_order":[{"character_id":100001,"order":[
            {"identifier":"main","enabled":true},
            {"identifier":"personaDescription","enabled":true},
            {"identifier":"chatHistory","enabled":true}
        ]}]
    })).await;
    assert_eq!(status, StatusCode::OK);
    let pid = imported["preset"]["id"].as_str().unwrap();
    assert_eq!(
        send_json(app, "PUT", &bind, json!({ "preset_id": pid }))
            .await
            .0,
        StatusCode::OK
    );
    common::seed_archived_prompts(json!({ "mode":"simple", "simple":{}, "floors":[] }));
    for query in [format!("character_id={cid}"), format!("session_id={sid}")] {
        let (status, preview) = send_json(
            app,
            "GET",
            &format!("/api/settings/prompt-preview?{query}"),
            json!({}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let layers = preview["layers"].as_array().unwrap();
        assert!(layers.iter().any(|l| l["source"] == "st_preset:专属主词"));
        assert!(layers
            .iter()
            .any(|l| l["source"] == "user_persona" && l["content"] == "仅用于专属面具的正文"));
        for suppressed in [
            "preset_tail",
            "simple_inject",
            "custom_template",
            "pov_anchor",
            "literary_enhancement",
            "literary_style",
            "literary_note",
            "reflection_advice",
        ] {
            assert!(
                !layers.iter().any(|l| l["source"] == suppressed),
                "多出 {suppressed}"
            );
        }
        assert!(!preview["warnings"]
            .as_array()
            .unwrap()
            .contains(&json!("template_missing_world_info")));
        let (status, messages) = send_json(
            app,
            "GET",
            &format!("/api/presets/preview?{query}"),
            json!({}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(messages["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["content"] == "仅用于专属面具的正文"));
    }
    let (_, global) = send_json(app, "GET", "/api/settings/prompt-preview", json!({})).await;
    assert!(!global["layers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l["source"] == "preset_tail"));
    // 仅入库不会生成全局激活配置，从实际绑定的角色快照构造关闭面具的用例。
    assert!(imported["config"].is_null());
    let (status, bound) = send_json(
        app,
        "GET",
        &format!("/api/prompt-inject?character_id={cid}"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bound["config"]["active_preset_id"], pid);
    let mut disabled = bound["config"].clone();
    let order = disabled["st_preset"]["prompt_order"]
        .as_array_mut()
        .unwrap();
    let slot = order
        .iter_mut()
        .find(|e| e["identifier"] == "personaDescription")
        .unwrap();
    slot["enabled"] = json!(false);
    common::seed_archived_prompts(json!(disabled));
    let (status, no_marker) =
        send_json(app, "GET", "/api/settings/prompt-preview", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let layers = no_marker["layers"].as_array().unwrap();
    assert!(layers.iter().any(|l| l["source"] == "st_preset:专属主词"));
    assert!(!layers.iter().any(|l| l["source"] == "user_persona"));
    let _ = send_json(
        app,
        "PUT",
        &bind,
        json!({ "preset_id": previous_presets["character_bindings"][cid] }),
    )
    .await;
    let _ = send_json(app, "DELETE", &format!("/api/presets/{pid}"), json!({})).await;
    common::seed_archived_prompts(json!(previous["config"]));
    let _ = send_json(
        app,
        "PUT",
        "/api/user-persona",
        json!({ "config": old_persona["config"] }),
    )
    .await;
    let mut restore = json!({});
    for k in edit.as_object().unwrap().keys() {
        restore[k] = initial[k].clone();
    }
    let _ = send_json(app, "PUT", "/api/settings", restore).await;
}

#[tokio::test]
async fn prompt_preview_rejects_retired_targets() {
    let _guard = test_lock().await;
    let app = test_app();

    for url in [
        "/api/settings/prompt-preview",
        "/api/settings/prompt-preview?mode=roleplay",
    ] {
        let (status, preview) = send_json(app, "GET", url, json!({})).await;
        assert_eq!(status, StatusCode::OK);
        assert!(preview.get("mode").is_none());
        let layers = preview["layers"].as_array().expect("缺少酒馆预览层");
        assert!(!layers.is_empty());
        for layer in layers {
            let source = layer["source"].as_str().expect("预览层必须有来源");
            assert!(!source.starts_with("task_") && source != "runtime_prompt");
        }
    }
    for mode in ["task", "unknown"] {
        let url = format!("/api/settings/prompt-preview?mode={mode}");
        let (status, error) = send_json(app, "GET", &url, json!({})).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(error.get("layers").is_none());
    }
}

/// WB-E 提示层(遗留 L31):自定义角色扮演模板缺 `{{world_info}}` 时,预览必须给出结构化告警。
/// 契约本身不变(Custom Prompt 完整替换、不是追加,常驻条目确实不注入),缺的是可见性。
#[tokio::test]
async fn prompt_preview_warns_when_template_lacks_world_info() {
    let _guard = test_lock().await;
    let app = test_app();

    // 现场值(共享 app;净零复位目标)
    let (_, before) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    let prompt_before = before["agent_system_prompt"].clone();

    let put_prompt = |text: &str| {
        let body = json!({ "agent_system_prompt": text });
        async move { send_json(app, "PUT", "/api/settings?mode=roleplay", body).await }
    };
    async fn preview_warnings(query: &str) -> Value {
        let (status, preview) = send_json(test_app(), "GET", query, json!({})).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            preview["warnings"].is_array(),
            "响应必须始终带 warnings 数组(空集也要可判别):{preview}"
        );
        preview["warnings"].clone()
    }

    // 1) 缺占位符 → 告警
    let (status, r) = put_prompt("你是{{char}},按设定回答,不要出戏。").await;
    assert_eq!(status, StatusCode::OK, "写模板失败:{r}");
    assert!(
        preview_warnings("/api/settings/prompt-preview")
            .await
            .as_array()
            .unwrap()
            .iter()
            .any(|w| *w == json!("template_missing_world_info")),
        "缺 {{{{world_info}}}} 的自定义模板必须告警"
    );

    // 2) 写了占位符后消除相应告警。
    let (status, r) = put_prompt("你是{{char}}:\n{{world_info}}\n按设定回答。").await;
    assert_eq!(status, StatusCode::OK, "写模板失败:{r}");
    let warnings = preview_warnings("/api/settings/prompt-preview").await;
    assert!(
        !warnings
            .as_array()
            .unwrap()
            .iter()
            .any(|w| *w == json!("template_missing_world_info")),
        "写了 {{{{world_info}}}} 不应告警:{warnings}"
    );

    // 3) 兼容旧酒馆查询的调用者也应看到相同的世界书告警。
    let (status, _) = put_prompt("同样缺少占位符的酒馆模板").await;
    assert_eq!(status, StatusCode::OK);
    let warnings = preview_warnings("/api/settings/prompt-preview?mode=roleplay").await;
    assert!(warnings
        .as_array()
        .unwrap()
        .contains(&json!("template_missing_world_info")));

    // 卫生复位:写回现场值
    let (status, r) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "agent_system_prompt": prompt_before }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "复位失败:{r}");
}

/// 未指定目标时忽略旧键，明确指定已退役目标时拒绝整次写入，防止修改酒馆设置。
#[tokio::test]
async fn retired_task_switches_ignored_by_settings_api() {
    let _guard = test_lock().await;
    let app = test_app();

    let (status, initial) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let initial_prompt = initial["agent_system_prompt"].clone();
    assert!(initial_prompt.is_string());
    for mode in ["task", "unknown"] {
        let url = format!("/api/settings?mode={mode}");
        let (status, error) = send_json(app, "GET", &url, json!({})).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(error.get("agent_system_prompt").is_none());
        let (status, error) = send_json(
            app,
            "PUT",
            &url,
            json!({
                "agent_system_prompt": "拒绝跨目标写入",
                "task_persona_full": true,
            }),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(error.get("settings").is_none());
    }

    let (status, result) = send_json(
        app,
        "PUT",
        "/api/settings",
        json!({
            "task_persona_full": true,
            "task_prompt_inject_enabled": true,
            "task_literary_bundle_enabled": true,
            "task": { "agent_system_prompt": "停用的覆盖层" }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, current) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    for settings in [&current, &result["settings"]] {
        assert_eq!(settings["agent_system_prompt"], initial_prompt);
        let fields = settings.as_object().unwrap();
        assert!(fields
            .keys()
            .all(|name| name != "task" && !name.starts_with("task_")));
    }
}

/// 新装/首装(含 Android)设置接口返回非空的角色扮演默认提示词:
/// build_test_app 用全新临时数据目录(无 settings.json)→ 走 from_config 路径,
/// 正是手机端首装场景。修复前该字段为空串,面板与执行时都拿不到默认人设词。
#[tokio::test]
async fn roleplay_default_prompt_visible_on_fresh_install() {
    let _guard = test_lock().await;
    let app = test_app();
    let (status, s) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let p = s["agent_system_prompt"].as_str().unwrap_or("");
    assert!(!p.trim().is_empty(), "首装角色扮演默认提示词不得为空: {s}");
    for ph in [
        "{{char}}",
        "{{personality}}",
        "{{scenario}}",
        "{{world_info}}",
    ] {
        assert!(p.contains(ph), "默认词应含占位符 {ph} 供宏展开");
    }
    assert!(
        p.contains("Collaborative Fiction Studio") && p.contains("[Studio Craft & Direction]"),
        "默认词应含现代工作室导演总纲段: {p:.80}"
    );

    let (status, current) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(current["agent_system_prompt"], p);
}

/// 文学增强与自定义提示词只使用一份配置，旧字段无法打开另一份开关。
#[tokio::test]
async fn literary_bundle_is_shared_by_tavern_and_legacy_roleplay_urls() {
    let _guard = test_lock().await;
    let app = test_app();

    // 现场值(共享 app;净零复位目标)
    let (_, before_rp) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    let flat_before = before_rp["literary_bundle_enabled"].clone();
    assert!(flat_before.is_boolean(), "扁平开关应为布尔:{before_rp}");
    for (write_url, read_url, enabled) in [
        ("/api/settings", "/api/settings?mode=roleplay", true),
        ("/api/settings?mode=roleplay", "/api/settings", false),
    ] {
        let (status, result) = send_json(
            app,
            "PUT",
            write_url,
            json!({
                "literary_bundle_enabled": enabled,
                "task_literary_bundle_enabled": !enabled
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(result["settings"]["literary_bundle_enabled"], enabled);
        let (status, view) = send_json(app, "GET", read_url, json!({})).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(view["literary_bundle_enabled"], enabled);
        assert!(view.get("task_literary_bundle_enabled").is_none());
    }
    // 卫生复位(写回现场值;共享 app 对本用例之外零影响)
    let (status, _) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_bundle_enabled": flat_before }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

/// 文学能力包(LIT-3/LIT-6)预览同步:开关开时角色扮演预览应含「位置 4 增强段」「位置 0 文风段」
/// 与「位置 0 AN 段」三层(层号 4/0/0;文风段与 AN 段都经 untrusted 包裹,且**文风在 AN 之前**
/// 与真实拼装同序。
/// 共享 app 下取现场值写入 + 卫生复位(净零影响,顺序无关)。
#[tokio::test]
async fn prompt_preview_ignores_archived_literary_layers() {
    let _guard = test_lock().await;
    let app = test_app();

    // 现场值(共享 app;净零复位目标)
    let (_, before_rp) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    let flat_before = before_rp["literary_bundle_enabled"].clone();
    let style_before = before_rp["literary_style_preset"].clone();

    // 先关(确保下游断言可判别),再开;同时选一档文风预设
    let (status, r) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_bundle_enabled": false }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "关包失败:{r}");
    let (status, r) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_bundle_enabled": true, "literary_style_preset": "plain" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "开包失败:{r}");

    let (status, preview) = send_json(app, "GET", "/api/settings/prompt-preview", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let layers = preview["layers"].as_array().unwrap();
    for retired in ["literary_enhancement", "literary_style", "literary_note"] {
        assert!(!layers.iter().any(|l| l["source"] == retired));
    }
    assert!(!preview.to_string().contains("【文学增强纪律】"));
    let (_, stored) = send_json(app, "GET", "/api/settings", json!({})).await;
    assert_eq!(stored["literary_style_preset"], "plain");
    assert_eq!(
        stored["agent_system_prompt"],
        before_rp["agent_system_prompt"]
    );

    // 已退役目标不应泄漏文风或作者注释。
    let (status, error) = send_json(
        app,
        "GET",
        "/api/settings/prompt-preview?mode=task",
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error.get("layers").is_none());

    // 卫生复位(写回现场值;共享 app 对本用例之外零影响)
    let (status, _) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_bundle_enabled": flat_before, "literary_style_preset": style_before }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

/// 旧人称开关和未知值都不能改变本轮提示词。
#[tokio::test]
async fn prompt_preview_ignores_archived_perspective_and_unknown_values() {
    let _guard = test_lock().await;
    let app = test_app();

    // 现场值(共享 app;净零复位目标)
    let (_, before_settings) =
        send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    let literary_before = before_settings["literary_bundle_enabled"].clone();
    let (_, before_inject) = send_json(app, "GET", "/api/prompt-inject", json!({})).await;
    let inject_before = before_inject["config"].clone();

    let (status, baseline) = send_json(app, "GET", "/api/settings/prompt-preview", json!({})).await;
    assert_eq!(status, StatusCode::OK);
    for pov in ["第一人称", "旁白"] {
        common::seed_archived_prompts(
            json!({"mode":"simple","simple":{"perspective_enabled":true,"perspective":pov},"floors":[]}),
        );
        let (status, preview) =
            send_json(app, "GET", "/api/settings/prompt-preview", json!({})).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(preview["layers"], baseline["layers"]);
        assert!(!preview["layers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["source"] == "pov_anchor"));
        assert!(!preview["warnings"]
            .as_array()
            .unwrap()
            .contains(&json!("perspective_unknown")));
    }

    let (status, error) = send_json(
        app,
        "GET",
        "/api/settings/prompt-preview?mode=task",
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(error.get("layers").is_none());

    // 卫生复位
    let (status, _) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_bundle_enabled": literary_before }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    common::seed_archived_prompts(json!(inject_before));
}

/// CARD-1:角色卡层必须是 metadata(不再冒充 system 层);步骤指令不再作为主层展示。
#[tokio::test]
async fn prompt_preview_card_layer_is_metadata_and_step_instruction_hidden() {
    let _guard = test_lock().await;
    let app = test_app();
    let (_, chars) = send_json(app, "GET", "/api/characters", json!({})).await;
    let list = chars
        .as_array()
        .cloned()
        .or_else(|| chars["characters"].as_array().cloned())
        .unwrap_or_default();
    let cid = list
        .first()
        .and_then(|c| c["id"].as_str())
        .expect("测试 app 应播种默认角色")
        .to_string();
    let (status, preview) = send_json(
        app,
        "GET",
        &format!("/api/settings/prompt-preview?character_id={cid}"),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "预览失败:{preview}");
    let layers = preview["layers"].as_array().cloned().unwrap_or_default();
    let card = layers
        .iter()
        .find(|l| l["source"] == json!("character_card_metadata"))
        .unwrap_or_else(|| panic!("缺角色卡 metadata 层:{preview}"));
    assert_eq!(card["role"], "metadata", "角色卡层不得再冒充 system:{card}");
    assert!(
        card["content"].as_str().unwrap_or("").contains("角色名"),
        "metadata 应展示角色名/描述:{card}"
    );
    assert!(
        !layers.iter().any(|l| l["source"]
            .as_str()
            .unwrap_or("")
            .starts_with("step_instruction")),
        "步骤指令不得作为主层展示:{preview}"
    );
}

/// 文学包选择型字段(LIT-6/LIT-7):未知取值 400(不静默回退、不落库);合法值往返;
/// 推荐档**显式选档才写入**既有三项数值、档间切换不重拍快照、选回空串**恢复写入前原值**
/// ——这一条与「恢复默认值」是两回事,故本用例特意把原值置成非默认值来判别。
/// 共享 app 下取现场值写入 + 卫生复位(净零影响,顺序无关)。
#[tokio::test]
async fn literary_presets_validate_and_recommend_round_trips() {
    let _guard = test_lock().await;
    let app = test_app();

    // 现场值(共享 app;净零复位目标)
    let (_, before) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    let style_before = before["literary_style_preset"].clone();
    let rec_before = before["literary_recommend_preset"].clone();
    let mode_before = before["compaction_mode"].clone();
    let thr_before = before["compaction_threshold"].clone();
    let keep_before = before["compaction_keep_recent"].clone();

    // ❶ 阈值是 f32(字段类型),JSON 往返后 0.7 会读成 0.699999988079071 —— 用容差比较
    let near = |v: &serde_json::Value, want: f32| {
        let got = v.as_f64().unwrap_or_default();
        assert!(
            (got - f64::from(want)).abs() < 1e-6,
            "阈值期望 {want},实际 {got}"
        );
    };

    // ① 未知取值 400(文风与推荐档各一),且不得落库
    let (status, r) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_style_preset": "noir" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "未知文风档应 400:{r}");
    assert!(
        r["error"]
            .as_str()
            .unwrap_or("")
            .contains("literary_style_preset"),
        "错误文案应指明字段:{r}"
    );
    let (status, r) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_recommend_preset": "epic" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "未知推荐档应 400:{r}");

    // ② 文风档往返(合法值;空 = 不注入也是合法值,见复位段)
    let (status, r) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_style_preset": "hardboiled" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "写文风档失败:{r}");
    let (_, after) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    assert_eq!(
        after["literary_style_preset"],
        json!("hardboiled"),
        "文风档应往返一致"
    );

    // ⑦ 400 的未知取值不得落库(上面两次 400 之后读回现场值应原样)
    let (_, after_400) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    assert_eq!(
        after_400["literary_recommend_preset"], rec_before,
        "400 的未知推荐档不得落库"
    );
    assert_eq!(
        after_400["compaction_threshold"].as_f64(),
        thr_before.as_f64(),
        "400 不得顺手改动既有数值"
    );

    // ③ 预置**非默认**原值:证明「恢复原值」不是「恢复默认值」
    let (status, r) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({
            "compaction_mode": "manual",
            "compaction_threshold": 0.62,
            "compaction_keep_recent": 13,
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "预置非默认原值失败:{r}");

    // ④ 首次选档 → 写入档值(长篇:auto / 0.7 / 8)
    let (status, r) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_recommend_preset": "long" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "选档失败:{r}");
    let (_, v) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    assert_eq!(v["literary_recommend_preset"], json!("long"));
    assert_eq!(v["compaction_mode"], json!("auto"));
    near(&v["compaction_threshold"], 0.7);
    assert_eq!(v["compaction_keep_recent"], json!(8));

    // ⑤ 档间切换 → 换档值,快照仍是「采纳前」(中篇:auto / 0.75 / 6)
    let (status, r) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_recommend_preset": "medium" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "换档失败:{r}");
    let (_, v) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    near(&v["compaction_threshold"], 0.75);
    assert_eq!(v["compaction_keep_recent"], json!(6));

    // ⑥ 选回「不改变」→ 恢复**写入前原值**(0.62 / 13 / manual),不是默认值(0.8 / 4 / off)
    let (status, r) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_recommend_preset": "" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "回退失败:{r}");
    let (_, v) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    assert_eq!(v["literary_recommend_preset"], json!(""));
    assert_eq!(
        v["compaction_mode"],
        json!("manual"),
        "应恢复写入前原值(非默认 off)"
    );
    near(&v["compaction_threshold"], 0.62); // 应恢复写入前原值(非默认 0.8)
    assert_eq!(
        v["compaction_keep_recent"],
        json!(13),
        "应恢复写入前原值(非默认 4)"
    );

    // 卫生复位(写回现场值;共享 app 对本用例之外零影响)
    let (status, _) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({
            "literary_style_preset": style_before,
            "literary_recommend_preset": rec_before,
            "compaction_mode": mode_before,
            "compaction_threshold": thr_before,
            "compaction_keep_recent": keep_before,
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

/// 旧开关和普通保存都不能改变原文，包括恰好等于旧默认词的文本。
#[tokio::test]
async fn retired_literary_switch_never_rewrites_saved_prompts() {
    let _guard = test_lock().await;
    let app = test_app();

    // 现场值(共享 app;净零复位目标)
    let (_, before) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    let prompt_before = before["reflect_prompt"].clone();
    let bundle_before = before["literary_bundle_enabled"].clone();
    let lit_default = default_literary_reflect_prompt();
    let plain_default = default_reflect_prompt();

    // ① 置成「未自定义」(= 内置现行默认)、开关关
    let (status, r) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_bundle_enabled": false, "reflect_prompt": plain_default }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "预置失败:{r}");
    let (_, v) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    assert_eq!(
        v["reflect_prompt"],
        json!(plain_default),
        "开关关 → 逐字等于现行版"
    );

    for (enabled, original) in [(true, &plain_default), (false, &lit_default)] {
        let (status, _) = send_json(
            app,
            "PUT",
            "/api/settings",
            json!({
                "reflect_prompt": original,
                "agent_system_prompt": before["agent_system_prompt"],
                "literary_bundle_enabled": enabled
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = send_json(
            app,
            "PUT",
            "/api/settings",
            json!({"mvu_vars_position":"system"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (_, stored) = send_json(app, "GET", "/api/settings", json!({})).await;
        assert_eq!(stored["reflect_prompt"], *original);
        assert_eq!(stored["agent_system_prompt"], before["agent_system_prompt"]);
    }

    // ④ 自定义文本不被覆盖(开关开也不动)
    let (status, _) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_bundle_enabled": true, "reflect_prompt": "CUSTOM-REFLECT-MARK" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, v) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    assert_eq!(
        v["reflect_prompt"],
        json!("CUSTOM-REFLECT-MARK"),
        "自定义文本必须逐字优先"
    );

    // ⑤ 空串是「显式关闭反思」的有效值,不得被回填
    let (status, _) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "reflect_prompt": "" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, v) = send_json(app, "GET", "/api/settings?mode=roleplay", json!({})).await;
    assert_eq!(v["reflect_prompt"], json!(""), "空串不得回填");

    // 卫生复位(写回现场值;共享 app 对本用例之外零影响)
    let (status, _) = send_json(
        app,
        "PUT",
        "/api/settings?mode=roleplay",
        json!({ "literary_bundle_enabled": bundle_before, "reflect_prompt": prompt_before, "mvu_vars_position":before["mvu_vars_position"], "agent_system_prompt": before["agent_system_prompt"] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}
