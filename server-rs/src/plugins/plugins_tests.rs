#![cfg(test)]
use super::*;
use serde_json::json;

fn eval(script: &str, args: Value) -> Result<String, String> {
    eval_tool_script(script, args)
}

/// 批量导入的预校验(单一出处):JSON 结构 / name / script 非空 / 名称格式 / 脚本语法,
/// 与 `parse_file` 走同一函数——写入前就把坏条目拦住,不落坏文件、不覆盖同名旧文件
#[test]
fn parse_plugin_json_enforces_load_time_gates() {
    let ok = r#"{"name":"weather_tool","description":"d","script":"return args.x"}"#;
    assert_eq!(parse_plugin_json(ok).unwrap().name, "weather_tool");
    // folder 是可选元数据:缺省空串,给了就透传
    assert_eq!(parse_plugin_json(ok).unwrap().folder, "");
    let grouped =
        r#"{"name":"a_tool","description":"d","script":"return 1","folder":"工具/天气"}"#;
    assert_eq!(parse_plugin_json(grouped).unwrap().folder, "工具/天气");

    assert!(parse_plugin_json("{不是 JSON").is_err(), "非法 JSON 应拒");
    assert!(
        parse_plugin_json(r#"{"name":"a_tool","script":"return 1"}"#).is_err(),
        "description 缺失按既有线格式拒绝(与 upload 口径一致)"
    );
    assert!(parse_plugin_json(r#"{"name":"","description":"d","script":"x"}"#).is_err());
    assert!(parse_plugin_json(r#"{"name":"a_tool","description":"d","script":""}"#).is_err());
    // 名称格式闸门(L19)对批量导入同样生效:大写/保留前缀都拒
    assert!(
        parse_plugin_json(r#"{"name":"Weather","description":"d","script":"return 1"}"#)
            .is_err()
    );
    assert!(
        parse_plugin_json(r#"{"name":"mcp_tool","description":"d","script":"return 1"}"#)
            .is_err()
    );
    // 脚本语法闸门(PLGM 1.2):形态错误在写入前拦下
    assert!(parse_plugin_json(
        r#"{"name":"a_tool","description":"d","script":"if (args.x) { return 1 }"}"#
    )
    .is_err());
}

/// folder(IMPHUB 附件管理):旧插件文件(无 folder 键)照常加载且 folder 为空串;
/// 带 folder 的文件解析后携带该值。加载器**不消费** folder——注册语义与它无关。
#[test]
fn loader_reads_folder_and_tolerates_legacy_files() {
    let dir = crate::utils::test_support::TempDataDir::new("plugin-folder");
    std::fs::write(
        dir.join("legacy.json"),
        r#"{"name":"legacy_tool","description":"旧","script":"return args.x"}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("grouped.json"),
        r#"{"name":"grouped_tool","description":"新","script":"return args.x","folder":"工具/天气"}"#,
    )
    .unwrap();
    let loader = ToolPluginLoader::new(dir.path().to_path_buf());
    let (loaded, errors) = loader.parse_all();
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(loaded.len(), 2, "两条都应解析成功");
    let legacy = loaded.iter().find(|p| p.file == "legacy.json").unwrap();
    assert_eq!(legacy.folder, "", "旧文件缺 folder 键 → 空串");
    let grouped = loaded.iter().find(|p| p.file == "grouped.json").unwrap();
    assert_eq!(grouped.folder, "工具/天气");
}

/// 回归:top_level_find 必须先判断目标字符再更新括号深度,
/// 否则 '(' 永远匹配不到,函数调用分支(JSON.stringify/Math.*/String/Number)不可达。
#[test]
fn tool_plugin_function_call_works() {
    // Math.max/min 返回 f64,JSON 序列化带 .0
    assert_eq!(
        eval(
            "result = Math.max(args.min, Math.min(args.max, args.value))",
            json!({"value": 150, "min": 0, "max": 100})
        )
        .unwrap(),
        "100.0"
    );
    assert_eq!(
        eval(
            "result = Math.max(args.min, Math.min(args.max, args.value))",
            json!({"value": -5, "min": 0, "max": 100})
        )
        .unwrap(),
        "0.0"
    );
    assert_eq!(
        eval("return JSON.stringify(args.text)", json!({"text": "你好"})).unwrap(),
        "\"你好\""
    );
    assert_eq!(
        eval("return String(Math.floor(args.n))", json!({"n": 3.7})).unwrap(),
        "3.0"
    );
}

/// 三元 + 对象字面量返回(score_eval 示范插件的脚本)
#[test]
fn tool_plugin_ternary_object_works() {
    let script = r#"result = args.score >= args.pass ? {"passed": true, "grade": "合格"} : {"passed": false, "grade": "待改进"}"#;
    assert!(eval(script, json!({"score": 85, "pass": 60}))
        .unwrap()
        .contains("合格"));
    assert!(eval(script, json!({"score": 40, "pass": 60}))
        .unwrap()
        .contains("待改进"));
}

/// 名称格式校验(安全加固,known-limitations L19):
/// 合法名通过;**保留前缀/非法字符/大写/超长**一律拒绝。
///
/// 这条约束的意义是防**命名空间伪造**:授权裁决按工具名判风险与来源,
/// 若插件能叫 `mcp_fs_read`,它就会被误当作 MCP 工具。
#[test]
fn plugin_name_validation_rejects_reserved_and_invalid_names() {
    // 合法:小写字母开头 + 小写/数字/下划线
    for ok in ["weather", "score_eval", "my_tool_2", "a"] {
        assert!(
            validate_plugin_name(ok).is_ok(),
            "应接受合法名: {ok} → {:?}",
            validate_plugin_name(ok)
        );
    }
    // 保留前缀:防命名空间伪造
    assert!(
        validate_plugin_name("mcp_fs_read").is_err(),
        "不得冒用 mcp_ 前缀"
    );
    assert!(validate_plugin_name("mcp_x").is_err());
    assert!(
        validate_plugin_name("agentgo").is_err(),
        "不得冒用 agent 域前缀"
    );
    // 非法字符 / 大写 / 首字符非字母
    assert!(validate_plugin_name("").is_err());
    assert!(validate_plugin_name("Weather").is_err(), "大写应拒绝");
    assert!(validate_plugin_name("1tool").is_err(), "数字开头应拒绝");
    assert!(validate_plugin_name("my-tool").is_err(), "连字符应拒绝");
    assert!(validate_plugin_name("my tool").is_err(), "空格应拒绝");
    assert!(validate_plugin_name("工具").is_err(), "非 ASCII 应拒绝");
    assert!(
        validate_plugin_name("../evil").is_err(),
        "路径穿越样式应拒绝"
    );
    // 超长
    assert!(validate_plugin_name(&"a".repeat(49)).is_err(), "超长应拒绝");
    assert!(validate_plugin_name(&"a".repeat(48)).is_ok(), "48 恰好合法");
}

/// 求值器 v2(2026-10-07):多级成员链 + 下标 + 中间变量 + 混合拼接。
#[test]
fn tool_plugin_chain_index_statements_work() {
    // 中间变量 + 多级链(args.user.name)+ 下标(args.tags[0])+ .length + 拼接
    let script = "who = args.user.name\nfirst = args.tags[0]\ncount = args.tags.length\nresult = \"「\" + first + \"」是 \" + who + \" 的第 1/\" + count + \" 个标签\"";
    assert_eq!(
        eval(
            script,
            json!({"user": {"name": "阿明"}, "tags": ["勇气", "温柔"]})
        )
        .unwrap(),
        "「勇气」是 阿明 的第 1/2 个标签"
    );
    // 分号分隔 + 下标(变量作下标)+ 方法链
    assert_eq!(
        eval(
            "i = 1; tags = args.tags; return tags[i].toUpperCase()",
            json!({"tags": ["a", "b"]})
        )
        .unwrap(),
        "B"
    );
    // 数值与字符串混合拼接(数值沿既有 serde_json 形态)
    assert_eq!(
        eval("return \"n=\" + args.n", json!({"n": 5})).unwrap(),
        "n=5"
    );
    // 字面量拼接(旧版把整串当单一字符串字面量,v2 修复点)
    assert_eq!(eval("return \"a\" + \"b\"", json!({})).unwrap(), "ab");
    // 数值对数值仍是算术(f64 形态与旧版一致)
    assert_eq!(eval("return 1 + 2", json!({})).unwrap(), "3.0");
    // 逻辑组合(旧版比较先行会报错,v2 修复点)
    assert_eq!(
        eval(
            "result = args.a > 1 && args.b < 3 ? \"ok\" : \"no\"",
            json!({"a": 2, "b": 2})
        )
        .unwrap(),
        "ok"
    );
}

/// 缺失语义:args 直接属性缺失 → 空串(整链短路);嵌套缺键 → 显式报错。
#[test]
fn tool_plugin_missing_arg_short_circuits_but_nested_errors() {
    assert_eq!(eval("return args.city", json!({})).unwrap(), "");
    assert_eq!(
        eval("return \"城市:\" + args.city", json!({})).unwrap(),
        "城市:"
    );
    // 链中缺失一级:整链短路为空串,不报错
    assert_eq!(eval("return args.user.name", json!({})).unwrap(), "");
    // 一级存在但嵌套缺键:显式报错,含可用键提示
    let err = eval(
        "return args.user.nam",
        json!({"user": {"name": "x", "age": 1}}),
    )
    .unwrap_err();
    assert!(err.contains("nam"), "错误应含成员名: {err}");
    assert!(err.contains("age"), "错误应含可用键: {err}");
}

/// 显式报错:越界 / 类型不符 / 未知变量 / 尾余内容;缺失一级参与拼接仍是空串。
#[test]
fn tool_plugin_evaluation_errors_are_explicit() {
    let err = eval("return args.tags[5]", json!({"tags": ["a"]})).unwrap_err();
    assert!(err.contains("越界"), "越界应显式报错: {err}");
    let err = eval("return args.count.foo", json!({"count": 3})).unwrap_err();
    assert!(err.contains("无成员"), "类型不符应显式报错: {err}");
    let err = eval("return nope", json!({})).unwrap_err();
    assert!(err.contains("未知变量"), "{err}");
    let err = eval("return args.s.badMethod()", json!({"s": "x"})).unwrap_err();
    assert!(!err.is_empty(), "未知方法应报错: {err}");
    let err = eval("return args.a junk", json!({"a": 1})).unwrap_err();
    assert!(err.contains("多余内容"), "尾余内容应报错: {err}");
    assert_eq!(eval("return args.missing + \"x\"", json!({})).unwrap(), "x");
}

/// 加载期校验:合法脚本通过;形态错误 / 非白名单函数在加载期就拒绝(不再等调用)。
#[test]
fn validate_script_accepts_valid_and_rejects_broken() {
    for ok in [
        "return 1 + 2",
        "result = args.a",
        "x = 1\nreturn x + args.n",
        "who = args.user.name\nfirst = args.tags[0]\nresult = \"「\" + first + \"」\"",
        "return \"含(括号的文本\"",
        "return args.a.toUpperCase()",
        "result = args.score >= args.pass ? {\"passed\": true} : {\"passed\": false}",
    ] {
        assert!(
            validate_script(ok).is_ok(),
            "应通过: {ok} → {:?}",
            validate_script(ok)
        );
    }
    for bad in [
        "if (args.city) { return 1 }", // 不支持语句形态
        "return",                      // return 缺表达式
        "return foo(",                 // 括号不配平
        "return \"未闭合",             // 引号未闭合
        "return bar(args.x)",          // 非白名单函数
        "return args.s.substring(1)",  // 非白名单方法
        "x = 1",                       // 末句不是 return/result
        "args = 1\nreturn 1",          // 不得给 args 赋值
        "",                            // 空脚本
    ] {
        assert!(
            validate_script(bad).is_err(),
            "应拒绝: {bad} → {:?}",
            validate_script(bad)
        );
    }
}

/// 交叉网(PLGM 1.2 裁定 5):校验通过 ⇒ 语料求值必须成功;校验拒绝 ⇒ 求值也必须失败。
/// 防「校验器与求值器两套语法」漂移(允收从严:校验通过但求值因取值失败不算漂移)。
#[test]
fn validate_and_eval_agree_on_corpus() {
    let corpus: &[(&str, serde_json::Value)] = &[
        ("return args.tags[0]", json!({"tags": ["a"]})),
        ("return args.user.name", json!({})),
        (
            "result = args.score >= args.pass ? \"合格\" : \"待改进\"",
            json!({"score": 85, "pass": 60}),
        ),
        ("x = 1\nreturn x", json!({})),
        ("return 1 + 2", json!({})),
        ("return bar(args.x)", json!({})), // 校验拒绝 → 求值也失败
        ("if (x) { return 1 }", json!({})), // 校验拒绝 → 求值也失败
        ("return \"未闭合", json!({})),    // 校验拒绝 → 求值也失败
    ];
    for (script, args) in corpus {
        let v = validate_script(script);
        let e = eval(script, args.clone());
        if v.is_ok() {
            assert!(e.is_ok(), "校验通过则应可求值: {script} → {e:?}");
        } else {
            assert!(e.is_err(), "校验拒绝则求值也必须失败: {script} → {e:?}");
        }
    }
}

/// 加载期校验接入 parse_file:语法坏文件在解析阶段即拒(PLGM 1.2),并记录来源文件名。
#[test]
fn parse_file_records_name_and_validates_script() {
    let dir = std::env::temp_dir().join(format!("kedai-plugin-parse-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("good_plugin.json");
    std::fs::write(
        &good,
        r#"{"name": "good_plugin", "description": "测试", "script": "return args.a"}"#,
    )
    .unwrap();
    let loader = ToolPluginLoader::new(dir.clone());
    let loaded = loader.parse_file(&good).expect("合法插件应解析成功");
    assert_eq!(loaded.file, "good_plugin.json", "应记录来源文件名");
    assert_eq!(loaded.definition.name, "good_plugin");

    let bad = dir.join("bad_plugin.json");
    std::fs::write(
        &bad,
        r#"{"name": "bad_plugin", "description": "测试", "script": "if (args.a) { return 1 }"}"#,
    )
    .unwrap();
    let err = loader.parse_file(&bad).unwrap_err();
    assert!(
        err.contains("末句") || err.contains("语句"),
        "语法错误应在加载期报: {err}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
