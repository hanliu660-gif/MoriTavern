//! 独立覆盖同步后的数据重载与新设备恢复，保留父模块的私有调用边界。
use super::*;
use crate::utils::test_support::TempDataDir;
use tower::ServiceExt;
fn device(dir: &TempDataDir) -> Arc<AppState> {
    let mut cfg = crate::config::test_config();
    cfg.data_dir = dir.join("sample");
    cfg.images_dir = cfg.data_dir.join("images");
    cfg.imports_dir = cfg.data_dir.join("imports");
    cfg.data_root = None;
    cfg.auth_required = false;
    AppState::new(cfg).unwrap()
}

fn activate_host_for_test(app: &AppState, code: &str) {
    app.sync.lock().unwrap().set_lan_host(LanHostHandle {
        host_id: uuid::Uuid::new_v4().to_string(),
        lan_url: String::new(),
        lan_urls: vec![],
        expires_at: (chrono::Utc::now() + chrono::Duration::minutes(1)).to_rfc3339(),
        pair_code: code.to_owned(),
        shutdown: None,
    });
}

#[tokio::test]
async fn lan_status_check_only_reports_activity_and_change_counter() {
    let dir = TempDataDir::new("lan-local-revision");
    let host = device(&dir);
    activate_host_for_test(&host, &generate_pair_code());
    host.sync.lock().unwrap().note_lan_receive();
    let response = get_config(
        State(host.clone()),
        axum::extract::Query(ConfigQuery {
            lan_status_only: true,
        }),
    )
    .await;
    assert_eq!(
        response.headers()[axum::http::header::CACHE_CONTROL],
        "no-store"
    );
    let bytes = axum::body::to_bytes(response.into_body(), 256)
        .await
        .unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
        json!({"active":true,"receiving":false,"receive_revision":1})
    );
}

#[test]
fn sampling_survives_fresh_device_restart_and_unselected_scope() {
    let a = TempDataDir::new("sync-sampling-a");
    let b = TempDataDir::new("sync-sampling-b");
    let host = device(&a);
    let phone = device(&b);
    let data = &phone.config.data_dir;
    std::fs::write(host.config.data_dir.join("sync_sampling.json"),br#"{"default_temperature":1.23,"default_top_p":0.87,"default_max_tokens":1408,"max_context_tokens":32768}"#).unwrap();
    let bundle =
        sync_service::export_sync_bundle(&host.db, &host.config.data_dir, "source").unwrap();
    let r = sync_service::apply_sync_bundle(&phone.db, data, &bundle).unwrap();
    assert!(r.configs_applied);
    reload_memory_configs(&phone);
    assert_eq!(phone.settings_snapshot().default_max_tokens, 1408);
    drop(phone);
    let next = device(&b);
    let saved = next.settings_snapshot();
    assert_eq!(saved.max_context_tokens, 32768);
    assert_eq!(saved.default_temperature, 1.23);
    assert_eq!(saved.default_top_p, 0.87);
    let scope = SyncScope {
        configs: false,
        ..SyncScope::full()
    };
    let r = sync_service::apply_sync_bundle_mirror_scoped(
        &next.db,
        &next.config.data_dir,
        &bundle,
        &scope,
    )
    .unwrap();
    assert!(!r.configs_applied);
    assert_eq!(next.settings_snapshot().default_max_tokens, 1408);
}

#[tokio::test]
async fn data_guard_failed_save_keeps_revision_and_rejects_unsaved_scope() {
    let dir = TempDataDir::new("sync-failed-save");
    let app = device(&dir);
    let before = app.sync.lock().unwrap().config().to_view();
    let mut attempted = before.scope.clone();
    attempted.chats_and_usage = false;
    // 用目录挡住新文件的原子替换。只在专用临时库中模拟写入失败。
    let file = app.config.data_dir.join("sync.json");
    if file.is_file() {
        std::fs::remove_file(&file).unwrap();
    }
    std::fs::create_dir(&file).unwrap();
    let request = serde_json::from_value(json!({
        "expected_revision":before.revision, "scope":attempted,
    }))
    .unwrap();
    assert!(app.sync.lock().unwrap().update_config(request).is_err());
    let after = app.sync.lock().unwrap().config().to_view();
    assert_eq!(after.revision, before.revision);
    assert_eq!(after.scope, before.scope);
    let confirmation = SyncConfirmation {
        revision: after.revision,
        scope: json!(attempted),
    };
    assert!(confirmed_config(&app, "mirror", Some(&confirmation)).is_err());
}

#[tokio::test]
async fn data_guard_mirror_checks_scope_and_current_revision_before_io() {
    let dir = TempDataDir::new("sync-confirm");
    let app = device(&dir);
    let current = || serde_json::to_value(app.sync.lock().unwrap().config().to_view()).unwrap();
    let before = current();
    let mut changed = before["scope"].clone();
    changed["chats_and_usage"] = false.into();
    let save = |scope: serde_json::Value| {
        let input =
            serde_json::from_value(json!({"scope":scope, "expected_revision":before["revision"]}))
                .unwrap();
        app.sync.lock().unwrap().update_config(input)
    };
    save(changed.clone()).unwrap();
    let after = current();
    assert_ne!(before["revision"], after["revision"]);
    assert!(save(before["scope"].clone()).is_err());
    for direction in ["push", "pull"] {
        for confirmation in [
            serde_json::Value::Null,
            json!({"revision":before["revision"],"scope":changed}),
            json!({"revision":after["revision"],"scope":before["scope"]}),
            json!({"revision":after["revision"],"scope":{"chats_and_usage":false}}),
        ] {
            let body = json!({
                "direction":direction,"mode":"mirror","confirmation":confirmation,
                "lan_url":"http://127.0.0.1:1","pair_code":generate_pair_code(),
            });
            let run = || JsonBody(serde_json::from_value::<RunSyncBody>(body.clone()).unwrap());
            let state = || State(app.clone());
            assert_eq!(
                cloud_run(state(), run()).await.status(),
                StatusCode::CONFLICT
            );
            assert_eq!(
                run_webdav(state(), run()).await.status(),
                StatusCode::CONFLICT
            );
            let lan = JsonBody(serde_json::from_value(body).unwrap());
            assert_eq!(
                run_lan_sync(state(), lan).await.status(),
                StatusCode::CONFLICT
            );
        }
    }
    assert_eq!(current()["scope"], changed);
}

#[tokio::test]
async fn data_guard_lan_mirror_rejects_changed_receiver_revision() {
    let dir = TempDataDir::new("sync-receiver-confirm");
    let app = device(&dir);
    let state = LanPeerState {
        app: app.clone(),
        pair_code: generate_pair_code(),
    };
    let mut headers = HeaderMap::new();
    headers.insert(PAIR_HEADER, state.pair_code.parse().unwrap());
    let response = lan_manifest(State(state.clone())).await;
    let rev = response
        .headers()
        .get("x-mori-sync-revision")
        .unwrap()
        .clone();
    let change = serde_json::from_value(json!({"scope":{"chats_and_usage":false}})).unwrap();
    app.sync.lock().unwrap().update_config(change).unwrap();
    headers.insert(SYNC_MODE_HEADER, "mirror".parse().unwrap());
    headers.insert("x-mori-sync-revision", rev);
    assert_eq!(
        lan_get_bundle(State(state.clone()), headers.clone())
            .await
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        lan_post_bundle(State(state), headers, Bytes::new())
            .await
            .status(),
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn data_guard_lan_refuses_maintenance_and_restart_required() {
    let dir = TempDataDir::new("lan-maintenance");
    let app = device(&dir);
    let state = LanPeerState {
        app: app.clone(),
        pair_code: generate_pair_code(),
    };
    let router = lan_router(state.clone());
    let movement = app.db.data_activity.begin_move().unwrap();
    let check = || async {
        for (method, uri) in [
            ("GET", "/sync/manifest"),
            ("GET", "/sync/bundle"),
            ("GET", "/sync/media/avatars/a.png"),
            ("POST", "/sync/bundle"),
        ] {
            let request = axum::http::Request::builder()
                .method(method)
                .uri(uri)
                .header(PAIR_HEADER, &state.pair_code)
                .body(axum::body::Body::empty())
                .unwrap();
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::CONFLICT);
        }
    };
    check().await;
    movement.commit();
    check().await;
}

#[tokio::test]
async fn data_guard_active_lan_upload_blocks_move_before_the_last_byte() {
    let dir = TempDataDir::new("lan-busy");
    let app = device(&dir);
    let state = LanPeerState {
        app: app.clone(),
        pair_code: generate_pair_code(),
    };
    let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
    let (finish_tx, finish_rx) = tokio::sync::oneshot::channel::<()>();
    let body = axum::body::Body::from_stream(futures::stream::once(async move {
        started_tx.send(()).unwrap();
        finish_rx.await.unwrap();
        Ok::<Bytes, std::io::Error>(Bytes::from_static(b"invalid"))
    }));
    let request = axum::http::Request::post("/sync/bundle")
        .header(PAIR_HEADER, &state.pair_code)
        .body(body)
        .unwrap();
    let run = tokio::spawn(lan_router(state).oneshot(request));
    started_rx.await.unwrap();
    assert!(app.db.data_activity.begin_move().is_err());
    finish_tx.send(()).unwrap();
    assert_eq!(
        run.await.unwrap().unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    assert!(app.db.data_activity.begin_move().is_ok());
}

#[tokio::test]
async fn data_guard_lan_mirror_push_and_pull_preserve_both_unchecked_libraries() {
    let a = TempDataDir::new("guard-lan-a");
    let b = TempDataDir::new("guard-lan-b");
    let host = device(&a);
    let phone = device(&b);
    for (app, id) in [(&host, "host-only"), (&phone, "phone-only")] {
        app.db
            .write()
            .execute(
                "INSERT INTO sessions(id,character_id,title,created_at,updated_at)
             SELECT ?1,id,?1,'T','T' FROM characters LIMIT 1",
                [id],
            )
            .unwrap();
    }
    let request = serde_json::from_value(json!({"scope":{
        "characters_worldbooks":false,"chats_and_usage":false,"memory":false,
        "configs":true,"avatars":false,"gallery_images":false
    }}))
    .unwrap();
    let prefs = phone.sync.lock().unwrap().update_config(request).unwrap();
    let code = generate_pair_code();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    activate_host_for_test(&host, &code);
    let router = lan_router(LanPeerState {
        app: host.clone(),
        pair_code: code.clone(),
    });
    let serve = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    for (direction, origin, target) in [("push", &phone, &host), ("pull", &host, &phone)] {
        let preset = origin
            .preset_library
            .lock()
            .unwrap()
            .create(Default::default())
            .unwrap();
        origin
            .preset_library
            .lock()
            .unwrap()
            .set_active(Some(preset.id.clone()))
            .unwrap();
        let body = serde_json::from_value(json!({
            "lan_url":format!("http://{addr}"),"pair_code":code,"direction":direction,
            "mode":"mirror","sync_media":false,
            "confirmation":{"revision":prefs.revision,"scope":prefs.scope},
        }))
        .unwrap();
        let response = run_lan_sync(State(phone.clone()), JsonBody(body)).await;
        assert_eq!(response.status(), StatusCode::OK, "{direction}");
        assert_eq!(
            target.preset_library.lock().unwrap().active_id(),
            Some(preset.id.as_str())
        );
        for (app, id) in [(&host, "host-only"), (&phone, "phone-only")] {
            let retained: i64 = app
                .db
                .write()
                .query_row("SELECT COUNT(*) FROM sessions WHERE id=?1", [id], |r| {
                    r.get(0)
                })
                .unwrap();
            assert_eq!(retained, 1, "{direction}: {id}");
        }
    }
    serve.abort();
}

#[tokio::test]
async fn lan_push_pull_reloads_presets_on_both_devices() {
    let a = TempDataDir::new("lan-http-a");
    let b = TempDataDir::new("lan-http-b");
    let host = device(&a);
    let phone = device(&b);
    let pair_code = generate_pair_code();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    activate_host_for_test(&host, &pair_code);
    let router = lan_router(LanPeerState {
        app: host.clone(),
        pair_code: pair_code.clone(),
    });
    let serve = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let sync = |direction: &str| {
        run_lan_sync(
            State(phone.clone()),
            JsonBody(LanSyncRequest {
                lan_url: format!("http://{addr}"),
                pair_code: pair_code.clone(),
                direction: direction.to_owned(),
                mode: "merge".to_string(),
                confirmation: None,
                sync_media: true,
            }),
        )
    };
    let entry = phone
        .preset_library
        .lock()
        .unwrap()
        .create(Default::default())
        .unwrap();
    phone
        .preset_library
        .lock()
        .unwrap()
        .set_active(Some(entry.id.clone()))
        .unwrap();
    std::fs::create_dir_all(phone.config.data_dir.join("avatars")).unwrap();
    std::fs::write(phone.config.data_dir.join("avatars/a.png"), b"phone").unwrap();
    let result = sync("push").await;
    assert!(result.status().is_success(), "push {}", result.status());
    assert_eq!(
        host.preset_library.lock().unwrap().active_id(),
        Some(entry.id.as_str())
    );
    assert_eq!(
        std::fs::read(host.config.data_dir.join("avatars/a.png")).unwrap(),
        b"phone"
    );
    host.preset_library
        .lock()
        .unwrap()
        .create(Default::default())
        .unwrap();
    host.db.write().execute("UPDATE global_usage SET total_prompt=12,total_completion=8,total_tokens=20,updated_at='2099-01-01T00:00:00Z' WHERE id=1", []).unwrap();
    let result = sync("pull").await;
    assert!(result.status().is_success(), "pull {}", result.status());
    let body = axum::body::to_bytes(result.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let response: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let tokens: i64 = phone
        .db
        .write()
        .query_row(
            "SELECT total_tokens FROM global_usage WHERE id=1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tokens, 20);
    assert_eq!(
        response["report"]["usage_synced"], true,
        "LAN_REPORT_MISSING"
    );
    assert_eq!(phone.preset_library.lock().unwrap().list().len(), 2);
    serve.abort();
}
