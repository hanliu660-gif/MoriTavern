use super::*;

fn ctx() -> ToolContext {
    ToolContext {
        session_id: "s".into(),
        character_id: "c".into(),
        agent_depth: 0,
        scope: None,
        budget: None,
    }
}

#[test]
fn list_definitions_is_stable_by_name() {
    let reg = ToolRegistry::new();
    for name in ["zeta", "alpha", "middle"] {
        reg.register(
            ToolDefinition {
                name: name.into(),
                description: name.into(),
                parameters: serde_json::json!({}),
            },
            Arc::new(|_, _| Box::pin(async { Ok("ok".into()) })),
        );
    }

    let names: Vec<String> = reg
        .list_definitions()
        .into_iter()
        .map(|definition| definition.name)
        .collect();
    assert_eq!(names, vec!["alpha", "middle", "zeta"]);
}

/// P3-1(2026-09-14):工具定义快照的**失效正确性**。
/// 这是本优化唯一的风险点——漏失效会让新注册的工具(插件/MCP)不下发给模型。
/// 断言:① 重复读取命中同一 Arc(缓存生效);② 注册后缓存失效、新工具可见;
/// ③ 注销后同样失效。
#[test]
fn definitions_snapshot_invalidates_on_register_and_unregister() {
    let reg = ToolRegistry::new();
    let def = |n: &str| ToolDefinition {
        name: n.into(),
        description: n.into(),
        parameters: serde_json::json!({}),
    };
    let ex = || -> ToolExecutor { Arc::new(|_, _| Box::pin(async { Ok("ok".into()) }) as _) };

    reg.register(def("alpha"), ex());
    let first = reg.definitions_snapshot();
    let second = reg.definitions_snapshot();
    assert!(
        Arc::ptr_eq(&first, &second),
        "注册表未变时快照应命中同一 Arc(缓存生效)"
    );
    assert_eq!(first.len(), 1);

    // 注册新工具 → 快照必须失效
    reg.register(def("beta"), ex());
    let after_register = reg.definitions_snapshot();
    assert_eq!(after_register.len(), 2, "注册后快照必须失效并包含新工具");
    assert!(
        after_register.iter().any(|d| d.name == "beta"),
        "新注册工具必须出现在快照里"
    );
    assert!(
        !Arc::ptr_eq(&first, &after_register),
        "注册后应返回新构建的快照"
    );

    // 注销 → 快照必须失效
    reg.unregister("alpha");
    let after_unregister = reg.definitions_snapshot();
    assert_eq!(after_unregister.len(), 1, "注销后快照必须失效");
    assert_eq!(after_unregister[0].name, "beta");
}

/// 通过 ToolRegistrar 窄接口注册(插件/MCP 的实际路径)同样触发失效
#[test]
fn definitions_snapshot_invalidates_via_registrar_trait() {
    use crate::models::types::ToolRegistrar;
    let reg = ToolRegistry::new();
    reg.register(
        ToolDefinition {
            name: "builtin".into(),
            description: "内置".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| Box::pin(async { Ok("ok".into()) })),
    );
    assert_eq!(reg.definitions_snapshot().len(), 1);

    // 模拟 MCP 动态注册(经 &dyn ToolRegistrar)
    let registrar: &dyn ToolRegistrar = &reg;
    registrar.register_external(
        ToolDefinition {
            name: "mcp_demo_tool".into(),
            description: "外部".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| Box::pin(async { Ok("ok".into()) })),
        None,
        ToolOrigin::Mcp,
    );
    let snap = reg.definitions_snapshot();
    assert_eq!(snap.len(), 2, "经窄接口注册后快照必须失效");
    assert!(snap.iter().any(|d| d.name == "mcp_demo_tool"));
}

/// 按来源列名(R2 插件 sync 差集的地基):只回该来源、排序确定、与内置互不混入。
#[test]
fn names_by_origin_filters_and_sorts() {
    let reg = ToolRegistry::new();
    let ex = || {
        Arc::new(
            |_: serde_json::Value, _: crate::models::types::ToolContext| {
                Box::pin(async { Ok("ok".into()) })
                    as futures::future::BoxFuture<'static, Result<String, String>>
            },
        )
    };
    let def = |name: &str| ToolDefinition {
        name: name.into(),
        description: String::new(),
        parameters: serde_json::json!({}),
    };
    reg.register(def("builtin_b"), ex());
    reg.register_external(def("plugin_z"), ex(), None, ToolOrigin::Plugin);
    reg.register_external(def("plugin_a"), ex(), None, ToolOrigin::Plugin);
    reg.register_external(def("mcp_x_t"), ex(), None, ToolOrigin::Mcp);

    assert_eq!(
        reg.names_by_origin(ToolOrigin::Plugin),
        vec!["plugin_a".to_string(), "plugin_z".to_string()],
        "插件名应过滤 + 排序"
    );
    assert_eq!(reg.names_by_origin(ToolOrigin::Mcp), vec!["mcp_x_t"]);
    assert_eq!(reg.names_by_origin(ToolOrigin::Builtin), vec!["builtin_b"]);

    // 注销后差集收缩
    reg.unregister("plugin_a");
    assert_eq!(reg.names_by_origin(ToolOrigin::Plugin), vec!["plugin_z"]);
}

#[test]
fn tool_guidance_lists_builtin_with_when() {
    let reg = ToolRegistry::new();
    for (name, desc) in [("read", "读取资料"), ("role", "生成随机数")] {
        reg.register(
            ToolDefinition {
                name: name.into(),
                description: desc.into(),
                parameters: serde_json::json!({}),
            },
            Arc::new(|_, _| Box::pin(async { Ok("ok".into()) })),
        );
    }
    let g = reg.tool_guidance();
    assert!(g.contains("read"), "应含 read: {g}");
    assert!(g.contains("role"), "应含 role: {g}");
    assert!(g.contains("function calling"), "应说明调用方式: {g}");
    assert!(g.contains("随机数"), "应含 role 的调用时机: {g}");
}

#[test]
fn tool_guidance_for_only_lists_effective_definitions() {
    let reg = ToolRegistry::new();
    for name in ["read", "search"] {
        reg.register(
            ToolDefinition {
                name: name.into(),
                description: format!("{name} 功能"),
                parameters: serde_json::json!({}),
            },
            Arc::new(|_, _| Box::pin(async { Ok("ok".into()) })),
        );
    }
    let effective = vec![reg.get("read").unwrap().definition];
    let guidance = reg.tool_guidance_for(&effective);
    assert!(guidance.contains("read"));
    assert!(
        !guidance.contains("search"),
        "不应泄露不可见工具: {guidance}"
    );
}

#[test]
fn tool_guidance_unknown_tool_falls_back_to_description() {
    let reg = ToolRegistry::new();
    reg.register(
        ToolDefinition {
            name: "my_plugin".into(),
            description: "自定义插件功能".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| Box::pin(async { Ok("ok".into()) })),
    );
    let g = reg.tool_guidance();
    assert!(g.contains("my_plugin"), "应列名: {g}");
    assert!(g.contains("自定义插件功能"), "应回退 description: {g}");
}

#[test]
fn tool_guidance_empty_registry_returns_empty() {
    let reg = ToolRegistry::new();
    assert!(reg.tool_guidance().is_empty(), "空注册表应返回空串");
}

#[tokio::test]
async fn dangerous_tool_never_executes_without_explicit_authorization() {
    let reg = ToolRegistry::new();
    reg.register(
        ToolDefinition {
            name: "write".into(),
            description: "写入".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| Box::pin(async { Ok("不应执行".into()) })),
    );

    let error = reg.execute("write", "{}", ctx()).await.unwrap_err();
    assert!(error.to_string().contains("需要显式授权"));
}

#[tokio::test]
async fn session_authorization_allows_sensitive_tool() {
    let reg = ToolRegistry::new();
    reg.register(
        ToolDefinition {
            name: "memory_write".into(),
            description: "写记忆".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| Box::pin(async { Ok("已执行".into()) })),
    );
    reg.permissions()
        .authorize("memory_write", "session", "s")
        .unwrap();

    let output = reg.execute("memory_write", "{}", ctx()).await.unwrap();
    assert_eq!(output, "已执行");
}

#[tokio::test]
async fn test_register_and_execute() {
    let reg = ToolRegistry::new();
    reg.register(
        ToolDefinition {
            name: "calculator".into(),
            description: "calculator".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|args, _ctx| {
            Box::pin(async move { Ok(serde_json::to_string(&args).unwrap()) })
        }),
    );
    let out = reg
        .execute("calculator", r#"{"x":1}"#, ctx())
        .await
        .unwrap();
    assert!(out.contains("x"));
    assert!(reg.execute("nope", "{}", ctx()).await.is_err());
}

/// M2:工具执行超时——执行器超过 tool_timeout 时按失败返回,不再无限阻塞
#[tokio::test]
async fn tool_execution_times_out() {
    let reg = ToolRegistry::new().with_tool_timeout(Duration::from_millis(50));
    reg.register(
        ToolDefinition {
            name: "slow".into(),
            description: "慢工具".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| {
            Box::pin(async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                Ok("太慢".into())
            })
        }),
    );
    // slow 为未注册权限工具 → 权限裁决会拒绝,先授权会话放行
    reg.permissions().authorize("slow", "session", "s").unwrap();
    let err = reg.execute("slow", "{}", ctx()).await.unwrap_err();
    assert!(err.contains("执行超时"), "应返回超时错误,实际: {err}");
}

/// M2:已裁决执行接口(execute_with_decision)——跳过二次权限裁决,白名单放行路径可用。
/// 修复 Custom 白名单「外层放行、execute 内部再裁决拒绝」的双层冲突。
#[tokio::test]
async fn execute_with_decision_bypasses_second_permission_check() {
    let reg = ToolRegistry::new();
    reg.register(
        ToolDefinition {
            name: "write".into(),
            description: "写入".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| Box::pin(async { Ok("已写入".into()) })),
    );
    // 危险工具未授权:普通 execute 必须拒绝
    let err = reg.execute("write", "{}", ctx()).await.unwrap_err();
    assert!(err.contains("未执行"), "危险工具未授权时应拒绝: {err}");
    // 已裁决执行(白名单放行语义):应成功
    let decision = crate::tools::permissions::PermissionDecision {
        allowed: true,
        risk: crate::tools::permissions::ToolRisk::Dangerous,
        reason: "步骤白名单工具,自动放行".into(),
        code: None,
    };
    let out = reg
        .execute_with_decision("write", "{}", ctx(), &decision)
        .await
        .unwrap();
    assert_eq!(out, "已写入");
}

#[tokio::test]
async fn execute_with_decision_rejects_denied_decision() {
    let reg = ToolRegistry::new();
    reg.register(
        ToolDefinition {
            name: "calculator".into(),
            description: "计算".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| Box::pin(async { Ok("不应执行".into()) })),
    );
    let denied = PermissionDecision {
        allowed: false,
        risk: crate::tools::permissions::ToolRisk::Safe,
        reason: "测试拒绝".into(),
        code: None,
    };
    let error = reg
        .execute_with_decision("calculator", "{}", ctx(), &denied)
        .await
        .unwrap_err();
    assert!(error.contains("测试拒绝"));
}

#[tokio::test]
async fn tool_output_truncates_on_valid_utf8_boundary() {
    let reg = ToolRegistry::new().with_tool_timeout(Duration::from_secs(5));
    reg.register(
        ToolDefinition {
            name: "unicode-big".into(),
            description: "中文输出".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| Box::pin(async { Ok("中文😀".repeat(20 * 1024)) })),
    );
    reg.permissions()
        .authorize("unicode-big", "session", "s")
        .unwrap();
    let out = reg.execute("unicode-big", "{}", ctx()).await.unwrap();
    assert!(out.contains("输出已截断"));
    assert!(std::str::from_utf8(out.as_bytes()).is_ok());
}

/// **外层也必须保尾**(批次 2 HARNESS3-4):这一层的 64KB 字节预算在 exec 层的
/// 32K **字符**预算之外,两者是两层——CJK 输出下内层结果可达 ~98KB,若外层仍只保前缀,
/// 内层辛苦留下的失败摘要(构建/测试的结论都在尾部)会在这里被二次切掉。
#[tokio::test]
async fn tool_output_truncation_keeps_head_and_tail() {
    let reg = ToolRegistry::new().with_tool_timeout(Duration::from_secs(5));
    reg.register(
        ToolDefinition {
            name: "head-tail".into(),
            description: "头尾标记".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| {
            Box::pin(async {
                let mut s = String::from("HEAD-MARKER");
                s.push_str(&"y".repeat(100 * 1024));
                s.push_str("TAIL-MARKER: 2 tests failed");
                Ok(s)
            })
        }),
    );
    reg.permissions()
        .authorize("head-tail", "session", "s")
        .unwrap();
    let out = reg.execute("head-tail", "{}", ctx()).await.unwrap();
    assert!(out.contains("HEAD-MARKER"), "头部被丢");
    assert!(
        out.contains("TAIL-MARKER: 2 tests failed"),
        "尾部被外层切掉(旧实现只保前缀): 末尾 {}/{}",
        out.len(),
        MAX_TOOL_OUTPUT_BYTES
    );
    assert!(out.contains("输出已截断"));
    assert!(
        out.len() <= MAX_TOOL_OUTPUT_BYTES + 256,
        "保尾不等于放宽预算: {}",
        out.len()
    );
}

/// M2:工具输出超长截断——超限输出带截断标记,不整段撑爆上下文
#[tokio::test]
async fn tool_output_is_truncated_when_oversized() {
    let reg = ToolRegistry::new().with_tool_timeout(Duration::from_secs(5));
    reg.register(
        ToolDefinition {
            name: "big".into(),
            description: "大输出".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| Box::pin(async { Ok("x".repeat(80 * 1024)) })),
    );
    reg.permissions().authorize("big", "session", "s").unwrap();
    let out = reg.execute("big", "{}", ctx()).await.unwrap();
    assert!(
        out.contains("输出已截断"),
        "超长输出应带截断标记,实际长度 {}",
        out.len()
    );
    assert!(
        out.len() < 70 * 1024,
        "截断后应远小于原始 80KB: {}",
        out.len()
    );
}

/// 工具治理:两次构建注册表,工具定义序列化逐字节一致——
/// HashMap 无序,若 list_definitions 不排序,下发给模型的工具定义数组顺序会跨启动漂移,
/// 击穿 DeepSeek 逐字节前缀缓存。此测试守护该顺序稳定性。
#[test]
fn tool_definitions_serialize_identically_across_builds() {
    fn build_registry() -> ToolRegistry {
        let reg = ToolRegistry::new();
        // 注册顺序刻意乱序,验证输出不依赖插入顺序
        for name in ["zeta", "alpha", "middle", "read", "write"] {
            reg.register(
                ToolDefinition {
                    name: name.into(),
                    description: format!("{name} 工具"),
                    parameters: serde_json::json!({"type":"object"}),
                },
                Arc::new(|_, _| Box::pin(async { Ok("ok".into()) })),
            );
        }
        reg
    }
    let first = serde_json::to_string(&build_registry().list_definitions()).unwrap();
    let second = serde_json::to_string(&build_registry().list_definitions()).unwrap();
    assert_eq!(first, second, "两次构建的工具定义 JSON 必须逐字节一致");
    assert!(first.contains("alpha"), "定义序列化应含工具名: {first}");
}

/// 工具治理:错误文案可操作化——裸错误一律附「下一步」指引,模型可直接照做
#[tokio::test]
async fn error_messages_carry_next_step_guidance() {
    let reg = ToolRegistry::new().with_tool_timeout(Duration::from_millis(50));
    reg.register(
        ToolDefinition {
            name: "write".into(),
            description: "写入".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| {
            Box::pin(async {
                tokio::time::sleep(Duration::from_secs(5)).await;
                Ok("不应到达".into())
            })
        }),
    );
    // 未注册工具:补「查看可用能力/核对工具名」指引
    let missing = reg.execute("nope", "{}", ctx()).await.unwrap_err();
    assert!(
        missing.contains("todo") && missing.contains("区分大小写"),
        "未注册错误应含指引: {missing}"
    );
    // 权限拒绝:补「授权或改用只读工具」指引
    let denied = reg.execute("write", "{}", ctx()).await.unwrap_err();
    assert!(
        denied.contains("授权弹窗") && denied.contains("只读工具"),
        "权限拒绝应含指引: {denied}"
    );
    // 参数解析失败:补「对照 parameters 修正 JSON」指引
    reg.permissions()
        .authorize("write", "session", "s")
        .unwrap();
    let bad_args = reg.execute("write", "不是json", ctx()).await.unwrap_err();
    assert!(
        bad_args.contains("合法 JSON") && bad_args.contains("parameters"),
        "参数解析失败应含指引: {bad_args}"
    );
    // 超时:补「缩小范围重试/转后台」指引
    let timeout_err = reg.execute("write", "{}", ctx()).await.unwrap_err();
    assert!(
        timeout_err.contains("缩小参数范围") && timeout_err.contains("agentgo"),
        "超时错误应含指引: {timeout_err}"
    );
}

/// 批次 6.2:register_with_timeout 单工具超时覆盖注册表档——
/// 慢外部工具(MCP)可放宽到 120s 而不影响其余工具的 30s 默认。
#[tokio::test]
async fn register_with_timeout_overrides_registry_default() {
    let reg = ToolRegistry::new().with_tool_timeout(Duration::from_millis(50));
    // 自定义 5s 超时:执行器睡 100ms(超过注册表档 50ms)应成功——单工具档生效
    reg.register_with_timeout(
        ToolDefinition {
            name: "slow-mcp".into(),
            description: "慢外部工具".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| {
            Box::pin(async {
                tokio::time::sleep(Duration::from_millis(100)).await;
                Ok("慢但完成".into())
            })
        }),
        Some(Duration::from_secs(5)),
    );
    reg.permissions()
        .authorize("slow-mcp", "session", "s")
        .unwrap();
    let out = reg.execute("slow-mcp", "{}", ctx()).await.unwrap();
    assert_eq!(out, "慢但完成", "单工具 5s 档应覆盖注册表 50ms 档");

    // 对照:普通 register 仍跟随注册表档(50ms),睡 100ms 应超时
    reg.register(
        ToolDefinition {
            name: "slow-default".into(),
            description: "默认档慢工具".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| {
            Box::pin(async {
                tokio::time::sleep(Duration::from_millis(100)).await;
                Ok("不应到达".into())
            })
        }),
    );
    reg.permissions()
        .authorize("slow-default", "session", "s")
        .unwrap();
    let err = reg.execute("slow-default", "{}", ctx()).await.unwrap_err();
    assert!(err.contains("执行超时"), "默认档应超时: {err}");
}

/// 批次 6.2:缺省路径零变化——register 与 register_with_timeout(None) 等价(30s 生产档)
#[test]
fn register_default_timeout_unchanged() {
    assert_eq!(
        DEFAULT_TOOL_TIMEOUT,
        Duration::from_secs(30),
        "生产默认工具超时不得漂移(30s)"
    );
    let reg = ToolRegistry::new();
    reg.register(
        ToolDefinition {
            name: "plain".into(),
            description: "普通注册".into(),
            parameters: serde_json::json!({}),
        },
        Arc::new(|_, _| Box::pin(async { Ok("ok".into()) })),
    );
    assert!(
        reg.get("plain").unwrap().timeout.is_none(),
        "register 不应携带单工具超时(None = 跟随注册表档)"
    );
}
