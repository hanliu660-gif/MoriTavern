//! 只在隔离路由与合成资料中验证 Mori Plugin API v1，全程不访问模型。
use crate::common::{send_json, test_app, test_lock};
use axum::http::StatusCode;
use serde_json::{json, Value};

fn sample(id: &str, version: &str, main: &str) -> Value {
    json!([
        {"path":"manifest.json","text":json!({
            "apiVersion":1,"id":id,"name":"旅程","author":"内部测试","version":version,
            "minHostVersion":"0.5.5","entry":"main.js","types":["panel"],
            "permissions":["ui","storage","settings"],"assets":[],
            "settings":{"dark":{"type":"boolean","label":"深色","default":false}}
        }).to_string()},
        {"path":"main.js","text":main}
    ])
}

async fn hit(endpoint: &str, input: Value, status: StatusCode) -> Value {
    let path = format!("/api/mori/v1/{endpoint}");
    let method = if endpoint == "library" { "GET" } else { "POST" };
    let (actual, body) = send_json(test_app(), method, &path, input).await;
    assert_eq!(actual, status, "{path}");
    if !status.is_success() {
        assert!(body["error"].as_str().is_some_and(|v| !v.is_empty()));
        assert!(body["code"].is_string());
    }
    body
}

async fn ok(endpoint: &str, input: Value) -> Value {
    hit(endpoint, input, StatusCode::OK).await
}
fn uid() -> String {
    format!("test.p{}", uuid::Uuid::new_v4().simple())
}
fn context() -> Value {
    json!({"appearance":{"dark":true,"theme":"ink","mobile":false}})
}

#[tokio::test]
async fn mori_read_and_pack_are_deterministic_and_do_not_execute_the_plugin() {
    let _guard = test_lock().await;
    let lib = ok("library", json!({})).await;
    assert!(lib["libraryId"]
        .as_str()
        .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok()));
    assert!(lib["retained"].is_array() && lib["items"].is_array());
    let mut files = sample(&uid(), "1.0.0", "throw new Error('不应执行');");
    let inspected = ok("inspect", json!({"files":files})).await;
    files.as_array_mut().unwrap().reverse();
    let packed = ok("pack", json!({"files":files})).await;
    let roundtrip = ok("inspect", json!({"archive":packed["archive"]})).await;
    assert_eq!(inspected["digest"], packed["digest"]);
    assert_eq!(inspected, roundtrip);
    assert_eq!(lib, ok("library", json!({})).await);
}

#[tokio::test]
async fn mori_inspect_rejects_invalid_inputs_and_never_leaks_source() {
    let _guard = test_lock().await;
    let mut files = sample(&uid(), "1.0.0", "let synthetic_do_not_return = ;");
    let issue = hit("inspect", json!({"files":files}), StatusCode::BAD_REQUEST).await;
    assert!(!issue.to_string().contains("synthetic_do_not_return"));
    files[1]["text"] = json!("mori.ui.toast('hi');");
    for path in [
        "../main.js",
        "main.js",
        "Main.js",
        "ui/NUL.json",
        "ui/.bad.json",
        "locales/x/y.json",
        "assets/file.svg",
        "index.html",
    ] {
        let mut invalid = files.clone();
        invalid
            .as_array_mut()
            .unwrap()
            .push(json!({"path":path,"text":"{}"}));
        hit("inspect", json!({"files":invalid}), StatusCode::BAD_REQUEST).await;
    }
    hit(
        "inspect",
        json!({"files":files,"archive":""}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    hit(
        "inspect",
        json!({"files":sample(&uid(),"1.2","")}),
        StatusCode::BAD_REQUEST,
    )
    .await;
    hit(
        "inspect",
        json!({"files":sample("single","1.2.3","")}),
        StatusCode::BAD_REQUEST,
    )
    .await;
}

#[tokio::test]
async fn mori_preview_keeps_only_simulated_state_and_rejects_async_work() {
    let _guard = test_lock().await;
    let lib = ok("library", json!({})).await;
    let id = uid();
    let request = |main: &str| {
        json!({"files":sample(&id,"1.0.0",main),"context":context(),
       "event":{"type":"start"},"storage":{},"settings":{"dark":true}})
    };
    let result = ok(
        "preview",
        request("mori.storage.set('opened',1); mori.ui.toast('模拟操作');"),
    )
    .await;
    assert_eq!(result["revision"], "preview");
    assert_eq!(result["actions"][0]["text"], "模拟操作");
    for script in [
        "(async () => 1)();",
        "Promise.reject('synthetic_error');",
        "while(true){}",
        "throw new Error('synthetic_error');",
    ] {
        let issue = hit("preview", request(script), StatusCode::BAD_REQUEST).await;
        assert!(!issue.to_string().contains("synthetic_error"));
    }
    assert_eq!(lib, ok("library", json!({})).await);
}

fn identity(lib: &Value, id: &str, info: &Value) -> Value {
    json!({"libraryId":lib["libraryId"],"id":id,"revision":info["revision"]})
}

fn install(lib: &Value, pack: &Value, old: &Value) -> Value {
    json!({"libraryId":lib["libraryId"],"digest":pack["digest"],"archive":pack["archive"],"expectedRevision":old["revision"]})
}
fn invoke(mut state: Value) -> Value {
    state["context"] = context();
    state["event"] = json!({"type":"start"});
    state
}
async fn enable(lib: &Value, id: &str, info: &Value) -> Value {
    let mut state = identity(lib, id, info);
    state["permissions"] = info["manifest"]["permissions"].clone();
    ok("enable", state).await
}

#[tokio::test]
async fn mori_approved_upgrade_rollback_retention_and_stale_operations() {
    let _guard = test_lock().await;
    let lib = ok("library", json!({})).await;
    let id = uid();
    let files = sample(
        &id,
        "1.0.0",
        "mori.storage.set('n',(mori.storage.get('n')||0)+1);",
    );
    let pack = ok("pack", json!({"files":files})).await;
    let fresh = install(&lib, &pack, &Value::Null);
    let mut bad = fresh.clone();
    bad["digest"] = json!("mismatch");
    hit("install", bad, StatusCode::BAD_REQUEST).await;
    let initial = ok("install", fresh.clone()).await;
    assert_eq!(initial["enabled"], false);
    assert_eq!(initial["settings"]["dark"], false);
    let original = identity(&lib, &id, &initial);
    hit("run", invoke(original.clone()), StatusCode::FORBIDDEN).await;
    let mut partial = original.clone();
    partial["permissions"] = json!(["ui"]);
    hit("enable", partial, StatusCode::FORBIDDEN).await;
    let mut prefs = original;
    prefs["settings"] = json!({"dark":true});
    let changed = ok("settings", prefs).await;
    let on = enable(&lib, &id, &changed).await;
    let state = identity(&lib, &id, &on);
    for n in 1..=2 {
        let reply = ok("run", invoke(state.clone())).await;
        assert_eq!(reply["storage"]["s.n"], n);
        assert_eq!(reply["revision"], on["revision"]);
    }
    let mut wrong = state.clone();
    wrong["libraryId"] = json!(uid());
    hit("disable", wrong, StatusCode::CONFLICT).await;
    let off = ok("disable", state.clone()).await;
    hit("run", invoke(state.clone()), StatusCode::CONFLICT).await;
    let next = ok(
        "pack",
        json!({"files":sample(&id,"1.1.0","mori.ui.toast('下一版');")}),
    )
    .await;
    hit("install", install(&lib, &next, &on), StatusCode::CONFLICT).await;
    let upgraded = ok("install", install(&lib, &next, &off)).await;
    assert_eq!(upgraded["previous"]["version"], "1.0.0");
    assert_eq!(upgraded["enabled"], false);
    assert_eq!(upgraded["settings"]["dark"], true);
    let rolled = ok("rollback", identity(&lib, &id, &upgraded)).await;
    assert_eq!(rolled["manifest"]["version"], "1.0.0");
    assert!(rolled["previous"].is_null());
    let mut remove = identity(&lib, &id, &rolled);
    remove["deleteData"] = json!(false);
    ok("uninstall", remove.clone()).await;
    hit("export-data", state, StatusCode::CONFLICT).await;
    hit("install", fresh, StatusCode::CONFLICT).await;
    let library = ok("library", json!({})).await;
    let retained = library["retained"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap();
    let data = ok("export-data", identity(&lib, &id, retained)).await;
    assert_eq!(data["storage"]["s.n"], 2);
    assert!(data.get("archive").is_none());
    let mut restore = install(&lib, &pack, retained);
    hit("install", restore.clone(), StatusCode::CONFLICT).await;
    restore["reuseData"] = json!(true);
    let again = ok("install", restore).await;
    assert_ne!(again["revision"], initial["revision"]);
    let mut purge = identity(&lib, &id, &again);
    purge["deleteData"] = json!(true);
    ok("uninstall", purge).await;
    hit("source", identity(&lib, &id, &again), StatusCode::NOT_FOUND).await;
}

#[tokio::test]
async fn mori_runtime_failure_rolls_back_data_and_breaker_requires_new_approval() {
    let _guard = test_lock().await;
    let lib = ok("library", json!({})).await;
    let id = uid();
    let files = sample(
        &id,
        "1.0.0",
        "mori.storage.set('late',1); throw new Error('synthetic_private');",
    );
    let pack = ok("pack", json!({"files":files})).await;
    let info = ok("install", install(&lib, &pack, &Value::Null)).await;
    let on = enable(&lib, &id, &info).await;
    let call = invoke(identity(&lib, &id, &on));
    for _ in 0..3 {
        let issue = hit("run", call.clone(), StatusCode::BAD_REQUEST).await;
        assert!(!issue.to_string().contains("synthetic_private"));
    }
    hit("run", call, StatusCode::CONFLICT).await;
    let current = ok("library", json!({})).await;
    let failed = current["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["manifest"]["id"] == id)
        .unwrap();
    assert_eq!(failed["enabled"], false);
    assert_eq!(failed["failures"], 3);
    assert_eq!(
        ok("export-data", identity(&lib, &id, failed)).await["storage"],
        json!({})
    );
    let enabled = enable(&lib, &id, failed).await;
    let safe = json!({"libraryId":lib["libraryId"],"enabled":true,"expectedSafeMode":false});
    let stopped = ok("safe-mode", safe.clone()).await;
    assert_eq!(stopped["safeMode"], true);
    hit("safe-mode", safe, StatusCode::CONFLICT).await;
    hit(
        "run",
        invoke(identity(&lib, &id, &enabled)),
        StatusCode::CONFLICT,
    )
    .await;
    let item = stopped["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["manifest"]["id"] == id)
        .unwrap();
    let mut enable_body = identity(&lib, &id, item);
    enable_body["permissions"] = item["manifest"]["permissions"].clone();
    hit("enable", enable_body, StatusCode::FORBIDDEN).await;
    let resumed = ok(
        "safe-mode",
        json!({"libraryId":lib["libraryId"],"enabled":false,"expectedSafeMode":true}),
    )
    .await;
    let muted = resumed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["manifest"]["id"] == id)
        .unwrap();
    assert_eq!(muted["enabled"], false);
    let mut remove = identity(&lib, &id, muted);
    remove["deleteData"] = json!(true);
    ok("uninstall", remove).await;
}

fn paper_files() -> Value {
    use base64::{engine::general_purpose::STANDARD, Engine};
    json!([
        {"path":"manifest.json","text":include_str!("../../../examples/mori/paper/manifest.json")},
        {"path":"main.js","text":include_str!("../../../examples/mori/paper/main.js")},
        {"path":"README.md","text":include_str!("../../../examples/mori/paper/README.md")},
        {"path":"assets/grain.png","base64":STANDARD.encode(include_bytes!("../../../examples/mori/paper/assets/grain.png"))},
        {"path":"assets/sprig.png","base64":STANDARD.encode(include_bytes!("../../../examples/mori/paper/assets/sprig.png"))}
    ])
}
fn journal_files() -> Value {
    json!([
        {"path":"manifest.json","text":include_str!("../../../examples/mori/journal/manifest.json")},
        {"path":"main.js","text":include_str!("../../../examples/mori/journal/main.js")},
        {"path":"README.md","text":include_str!("../../../examples/mori/journal/README.md")}
    ])
}
#[tokio::test]
async fn mori_official_examples_run_in_the_same_sandbox_as_user_packages() {
    let _guard = test_lock().await;
    let lib = ok("library", json!({})).await;
    let paper = paper_files();
    let mut preview = json!({"files":paper,"context":context(),"event":{"type":"start"},"storage":{},"settings":{}});
    let reply = ok("preview", preview.clone()).await;
    assert_eq!(reply["view"]["theme"]["light"]["image"], "assets/grain.png");
    assert_eq!(
        reply["view"]["theme"]["dark"]["decoration"],
        "assets/sprig.png"
    );
    preview["files"] = journal_files();
    preview["event"] = json!({"type":"action","id":"mark"});
    preview["context"]["session"] = json!({"id":"synthetic-session","title":"临时剧情"});
    preview["context"]["messages"] = json!([{"id":1,"content":"森林","role":"assistant"}]);
    let reply = ok("preview", preview).await;
    assert_eq!(reply["view"]["panels"][0]["id"], "journal");
    assert!(reply["storage"]["v.notes"].is_array());
    assert_eq!(ok("library", json!({})).await, lib);

    // 以官方包的真实内容创建两个独立测试标识，验证主题互斥与显式切换。
    let mut one: Option<Value> = None;
    for _ in 0..2 {
        let id = uid();
        let mut files = paper.clone();
        let mut manifest: Value = serde_json::from_str(files[0]["text"].as_str().unwrap()).unwrap();
        manifest["id"] = json!(id);
        files[0]["text"] = json!(manifest.to_string());
        let pack = ok("pack", json!({"files":files})).await;
        let installed = ok("install", install(&lib, &pack, &Value::Null)).await;
        if let Some(mut first) = one.take() {
            let mut request = identity(&lib, &id, &installed);
            request["permissions"] = manifest["permissions"].clone();
            hit("enable", request, StatusCode::CONFLICT).await;
            first["deleteData"] = json!(true);
            ok("uninstall", first).await;
        }
        let on = enable(&lib, &id, &installed).await;
        let state = identity(&lib, &id, &on);
        let source = ok("source", state.clone()).await;
        assert_eq!(source["manifest"]["id"], id);
        let running = ok("run", invoke(state.clone())).await;
        assert_eq!(running["view"]["theme"]["font"], "serif");
        one = Some(state);
    }
    let mut remove = one.unwrap();
    remove["deleteData"] = json!(true);
    ok("uninstall", remove).await;
}

#[tokio::test]
async fn mori_retained_row_requires_new_revision_before_export_or_purge() {
    let _guard = test_lock().await;
    let lib = ok("library", json!({})).await;
    let id = uid();
    let pack = ok(
        "pack",
        json!({"files":sample(&id,"1.0.0","mori.storage.set('note','reserved');")}),
    )
    .await;
    let info = ok("install", install(&lib, &pack, &Value::Null)).await;
    let on = enable(&lib, &id, &info).await;
    let state = identity(&lib, &id, &on);
    ok("run", invoke(state.clone())).await;
    let mut remove = state.clone();
    remove["deleteData"] = json!(false);
    ok("uninstall", remove.clone()).await;
    let library = ok("library", json!({})).await;
    let retained = library["retained"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap();
    remove["deleteData"] = json!(true);
    hit("uninstall", remove, StatusCode::CONFLICT).await;
    let mut archived = identity(&lib, &id, retained);
    assert_eq!(
        ok("export-data", archived.clone()).await["storage"]["s.note"],
        "reserved"
    );
    hit("source", archived.clone(), StatusCode::NOT_FOUND).await;
    archived["deleteData"] = json!(true);
    ok("uninstall", archived).await;
    hit(
        "export-data",
        identity(&lib, &id, retained),
        StatusCode::NOT_FOUND,
    )
    .await;
}

#[tokio::test]
async fn mori_runtime_is_disposable_and_has_no_platform_bridge() {
    let _guard = test_lock().await;
    let id = uid();
    let request = |js: &str| json!({"files": sample(&id,"1.0.0",js),"context":context(),"event":{"type":"start"},"settings":{"dark":false},"storage":{}});
    let probe = request(
        r#"
       if (globalThis.once) throw Error('leaked');
       globalThis.once=true;
       for(const name of ['fetch','window','document','process','require','WebSocket','XMLHttpRequest','std','os','__kd_write_native','__kd_slash_native','__TAURI__']){
          if(typeof globalThis[name]!=='undefined')throw Error('host');
       }
       mori.ui.toast('ok');"#,
    );
    for _ in 0..2 {
        assert_eq!(
            ok("preview", probe.clone()).await["actions"][0]["text"],
            "ok"
        );
    }
    for code in [
        "new ArrayBuffer(64*1024*1024);",
        "(function iterate(){iterate()})();",
        "new Promise(()=>{});",
        "mori.plugin.onStart(async()=>{});",
        "mori.storage.set('n','x'.repeat(72000));",
    ] {
        hit("preview", request(code), StatusCode::BAD_REQUEST).await;
    }
    hit(
        "preview",
        request("mori.chat.current();"),
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_eq!(ok("preview", probe).await["actions"][0]["text"], "ok");
}
