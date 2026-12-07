#![cfg(test)]
use super::*;

/// 平台取屏判据:宿主桌面恒可用(安卓侧由无障碍服务状态决定,由模拟器全链验证)
#[cfg(not(target_os = "android"))]
#[test]
fn platform_capture_available_true_on_desktop() {
    assert!(platform_capture_available());
}

#[test]
fn plan_target_defaults_and_conflicts() {
    assert_eq!(plan_target(None, None, None).unwrap(), Target::Fullscreen);
    assert_eq!(
        plan_target(Some(1), None, None).unwrap(),
        Target::Display(1)
    );
    assert_eq!(
        plan_target(None, Some((-100, 0, 800, 600)), None).unwrap(),
        Target::Region {
            x: -100,
            y: 0,
            w: 800,
            h: 600
        }
    );
    assert_eq!(
        plan_target(None, None, Some("记事本")).unwrap(),
        Target::Window("记事本".into())
    );
    // 互斥与非法值
    assert!(plan_target(None, Some((0, 0, 10, 10)), Some("x")).is_err());
    assert!(plan_target(Some(0), None, Some("x")).is_err());
    assert!(plan_target(None, Some((0, 0, 0, 10)), None).is_err());
    assert!(plan_target(Some(-1), None, None).is_err());
    // 空白标题视为缺省
    assert_eq!(
        plan_target(None, None, Some("   ")).unwrap(),
        Target::Fullscreen
    );
}

#[test]
fn pick_window_prefers_exact_then_substring() {
    let titles = vec![
        "Kedai — 设置".to_string(),
        "记事本".to_string(),
        "项目 - 记事本".to_string(),
    ];
    // 精确优先:子串命中两个时,精确那个胜出
    assert_eq!(pick_window(&titles, "记事本").unwrap(), 1);
    // 子串唯一:命中「项目 - 记事本」
    assert_eq!(pick_window(&titles, "项目").unwrap(), 2);
    // 忽略大小写与首尾空白
    assert_eq!(pick_window(&titles, "  kedai — 设置 ").unwrap(), 0);
    assert_eq!(pick_window(&titles, "KEDAI").unwrap(), 0);
    // 子串命中多个 → 列出候选要求更精确
    let e = pick_window(&titles, "记").unwrap_err();
    assert!(e.contains("更精确"), "{e}");
    assert!(e.contains("记事本"), "{e}");
    // 零命中
    let e = pick_window(&titles, "不存在窗口").unwrap_err();
    assert!(e.contains("未找到"), "{e}");
}

/// 区域钳制(修复批次):屏内不变、部分越界钳制并标注、完全屏外 None、负原点屏兼容
#[test]
fn clamp_region_intersects_virtual_screen() {
    // 单屏 1920×1080,原点 (0,0):屏内区域原样返回
    assert_eq!(
        clamp_region((100, 100, 800, 600), (0, 0, 1920, 1080)),
        Some((100, 100, 800, 600, false))
    );
    // 右下越界:钳到屏边并标注 clamped
    assert_eq!(
        clamp_region((1800, 1000, 500, 500), (0, 0, 1920, 1080)),
        Some((1800, 1000, 120, 80, true))
    );
    // 完全在屏外(右侧)→ None(调用方给可操作报错)
    assert_eq!(clamp_region((2000, 0, 100, 100), (0, 0, 1920, 1080)), None);
    // 负原点虚拟屏(副屏在主屏左/上):负坐标是合法区域,不误判
    assert_eq!(
        clamp_region((-1000, -500, 400, 300), (-1000, -500, 2940, 1580)),
        Some((-1000, -500, 400, 300, false))
    );
    // 极端坐标不 panic 且判为屏外
    assert_eq!(
        clamp_region((i64::MAX, 0, 10, 10), (0, 0, 1920, 1080)),
        None
    );
}

#[test]
fn uniform_detection_and_bgra_conversion() {
    // 2x2 全同色 → uniform
    let bgra = [10u8, 20, 30, 255].repeat(4);
    let rgba = rgba_from_bgra(&bgra, 2, 2);
    assert_eq!(&rgba[..4], &[30, 20, 10, 255]);
    assert!(is_uniform(&rgba));
    // 改一个像素 → 非 uniform
    let mut bgra2 = bgra;
    bgra2[0] = 99;
    assert!(!is_uniform(&rgba_from_bgra(&bgra2, 2, 2)));
}

/// 开关默认关时,执行侧兜底明确拒绝(不触任何 GDI 调用)
#[tokio::test]
async fn screenshot_refused_when_switch_off() {
    let (_guard, deps) = ToolDeps::dummy_for_test();
    let ctx = crate::models::types::ToolContext {
        session_id: "s".into(),
        character_id: String::new(),
        agent_depth: 0,
        scope: None,
        budget: None,
    };
    #[cfg(windows)]
    {
        let e = screenshot_impl(&deps, &ctx, &json!({})).await.unwrap_err();
        assert!(e.contains("视觉与截图"), "{e}");
        assert!(e.contains("未启用"), "{e}");
    }
    #[cfg(not(windows))]
    {
        // 非 Windows:注册的实现直接给平台文案(本测试在桌面跑,此分支不执行)
        let _ = (&deps, &ctx);
    }
}

/// CU-1:急停置位 → 执行侧拒绝(CONTROL_STOPPED),审计恰一条 denied/refused、不落图
#[cfg(windows)]
#[tokio::test]
async fn screenshot_refused_when_control_stopped_and_audited() {
    use crate::services::computer_use;
    let (_guard, deps) = ToolDeps::dummy_for_test();
    // 打开截图开关:确保这一条是「急停」拦下的,而不是「未启用」(两者错误码必须可区分)
    deps.settings.lock().unwrap().vision_screenshot_enabled = true;
    deps.cu_control.stop();
    let ctx = crate::models::types::ToolContext {
        session_id: "s".into(),
        character_id: String::new(),
        agent_depth: 0,
        scope: None,
        budget: None,
    };
    let e = screenshot_impl(&deps, &ctx, &json!({})).await.unwrap_err();
    assert!(e.starts_with(computer_use::CONTROL_STOPPED_CODE), "{e}");

    let rows = computer_use::list(&deps.db, 10);
    assert_eq!(rows.len(), 1, "每次尝试恰一条审计");
    assert_eq!(rows[0].decision, "denied");
    assert_eq!(rows[0].result, "refused");
    assert_eq!(rows[0].error_code, "CONTROL_STOPPED");
    assert_eq!(rows[0].platform, "windows");
    assert_eq!(rows[0].action, "read_screen");
    assert_eq!(rows[0].source, "chat");
    assert!(
        rows[0].sha256.is_empty()
            && rows[0].image_ref.is_empty()
            && rows[0].png_bytes.is_none(),
        "被拒行不得带任何图像载荷痕迹"
    );

    // 恢复后同一调用不再走急停分支(用非法 region 在触碰 GDI 之前短路,不真截屏)
    deps.cu_control.resume();
    let e2 = screenshot_impl(
        &deps,
        &ctx,
        &json!({ "region": { "x": 0, "y": 0, "width": 0, "height": 0 } }),
    )
    .await
    .unwrap_err();
    assert!(e2.contains("width/height 必须 ≥ 1"), "{e2}");
    let rows = computer_use::list(&deps.db, 10);
    assert_eq!(rows.len(), 2, "第二次尝试同样恰一条");
    assert_eq!(rows[0].error_code, "CAPTURE_FAILED");
    assert_ne!(rows[0].error_code, "CONTROL_STOPPED");
}

/// CU-1:未启用(开关关)也落审计,错误码 CAPTURE_DISABLED(与急停可区分、也与执行错误可区分)
#[cfg(windows)]
#[tokio::test]
async fn screenshot_disabled_attempt_is_audited() {
    use crate::services::computer_use;
    let (_guard, deps) = ToolDeps::dummy_for_test();
    // 默认开关关;不置急停
    let ctx = crate::models::types::ToolContext {
        session_id: "task:t7".into(),
        character_id: String::new(),
        agent_depth: 0,
        scope: None,
        budget: None,
    };
    let e = screenshot_impl(&deps, &ctx, &json!({"window_title": "记事本"}))
        .await
        .unwrap_err();
    assert!(e.contains("未启用"), "{e}");
    let rows = computer_use::list(&deps.db, 10);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].error_code, "CAPTURE_DISABLED");
    assert_eq!(rows[0].result, "refused");
    // 任务模式虚拟会话:source=task 且 task_id 落库(与 bash 审计同口径)
    assert_eq!(rows[0].source, "task");
    assert_eq!(rows[0].task_id.as_deref(), Some("t7"));
    assert!(rows[0].session_id.is_none());
    // 失败行用参数级范围提示(拿不到解析后的 Target)
    assert_eq!(rows[0].target, "窗口「记事本」");
}

/// 参数级范围提示(审计失败行的 target):窗口优先,其次 region,再 display,缺省全屏
#[test]
fn target_hint_prefers_specific_scope() {
    assert_eq!(target_hint(&json!({})), "全屏");
    assert_eq!(target_hint(&json!({"display": 1})), "显示器 1");
    assert_eq!(
        target_hint(&json!({"region": {"x": 1, "y": 2, "width": 30, "height": 40}})),
        "区域 (1,2) 30×40"
    );
    assert_eq!(
        target_hint(&json!({"window_title": " 记事本 "})),
        "窗口「记事本」"
    );
    // 窗口优先于 region/display(与 plan_target 的互斥校验互补:提示取最具体者)
    assert_eq!(
        target_hint(&json!({"window_title": "x", "display": 0})),
        "窗口「x」"
    );
    // 空白标题视为缺省
    assert_eq!(target_hint(&json!({"window_title": "   "})), "全屏");
}

/// 真机手动验证(默认 `#[ignore]`,按 docs/经验.md 纪律以 `--ignored` 显式跑):
/// 真截一次主显示器,验证 GDI 全链(取 DC / BitBlt / GetDIBits / PNG 编码)在本机可用。
/// **只断言尺寸与编码有效性,不打印像素**(留证只记元数据)。
#[cfg(windows)]
#[tokio::test]
#[ignore = "真机手动验证:需要桌面会话,CI/无头环境不跑;以 --ignored 显式执行"]
async fn real_capture_primary_display_manual() {
    let shot = spawn_blocking(|| win::capture(&Target::Display(0)))
        .await
        .unwrap()
        .expect("主显示器截图应成功");
    assert!(shot.width > 0 && shot.height > 0, "应得到非零尺寸");
    assert!(shot.png.len() > 100, "PNG 编码应有实质内容");
    assert!(shot.desc.contains("显示器 1/"), "{}", shot.desc);
    eprintln!(
        "[manual] 截图留证(仅元数据):{}×{},DPI {},PNG {} 字节,单色={}",
        shot.width,
        shot.height,
        shot.dpi,
        shot.png.len(),
        shot.uniform
    );
}
