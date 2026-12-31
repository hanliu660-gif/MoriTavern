//! 自建云账号和同步接口。
use super::*;

#[derive(Debug, Deserialize)]
pub struct CloudInfoQuery {
    #[serde(default)]
    pub cloud_url: Option<String>,
}

pub async fn cloud_info(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(q): axum::extract::Query<CloudInfoQuery>,
) -> Response {
    let url = q
        .cloud_url
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            state
                .sync
                .lock()
                .map(|s| s.config().cloud_url.clone())
                .unwrap_or_default()
        });
    match sync_service::cloud::fetch_cloud_info(&url).await {
        Ok(info) => Json(json!({ "ok": true, "info": info })).into_response(),
        Err(e) => err_with_code(ErrorCode::Upstream, e, StatusCode::BAD_GATEWAY),
    }
}

#[derive(Debug, Deserialize)]
pub struct CloudRegisterBody {
    pub cloud_url: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub invite_code: Option<String>,
}

pub async fn cloud_register(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<CloudRegisterBody>,
) -> Response {
    match sync_service::cloud::register_cloud(
        &body.cloud_url,
        &body.username,
        &body.password,
        body.invite_code.as_deref(),
    )
    .await
    {
        Ok(outcome) => {
            let cfg_res = {
                let mut svc = state.sync.lock().unwrap_or_else(|e| e.into_inner());
                svc.save_cloud_session(
                    outcome.cloud_url.clone(),
                    outcome.user_id.clone(),
                    outcome.username.clone(),
                    &outcome.access_token,
                    &outcome.vault_key,
                    outcome.rev,
                )
            };
            match cfg_res {
                Ok(config) => Json(json!({
                    "ok": true,
                    "config": config,
                    "recovery_key": outcome.recovery_key,
                    "quota": {
                        "quota_bytes": outcome.quota_bytes,
                        "used_bytes": outcome.used_bytes,
                        "snapshot_bytes": outcome.snapshot_bytes,
                        "media_bytes": outcome.media_bytes,
                        "rev": outcome.rev,
                    }
                }))
                .into_response(),
                Err(e) => err_with_code(ErrorCode::Internal, e, StatusCode::INTERNAL_SERVER_ERROR),
            }
        }
        Err(e) => validation(e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CloudLoginBody {
    pub cloud_url: String,
    pub username: String,
    pub password: String,
}

pub async fn cloud_login(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<CloudLoginBody>,
) -> Response {
    match sync_service::cloud::login_cloud(&body.cloud_url, &body.username, &body.password).await {
        Ok(outcome) => {
            let cfg_res = {
                let mut svc = state.sync.lock().unwrap_or_else(|e| e.into_inner());
                svc.save_cloud_session(
                    outcome.cloud_url.clone(),
                    outcome.user_id.clone(),
                    outcome.username.clone(),
                    &outcome.access_token,
                    &outcome.vault_key,
                    outcome.rev,
                )
            };
            match cfg_res {
                Ok(config) => Json(json!({
                    "ok": true,
                    "config": config,
                    "quota": {
                        "quota_bytes": outcome.quota_bytes,
                        "used_bytes": outcome.used_bytes,
                        "snapshot_bytes": outcome.snapshot_bytes,
                        "media_bytes": outcome.media_bytes,
                        "rev": outcome.rev,
                    }
                }))
                .into_response(),
                Err(e) => err_with_code(ErrorCode::Internal, e, StatusCode::INTERNAL_SERVER_ERROR),
            }
        }
        Err(e) => validation(e),
    }
}

#[derive(Debug, Deserialize)]
pub struct CloudRecoverBody {
    pub cloud_url: String,
    pub username: String,
    pub recovery_key: String,
    pub new_password: String,
}

pub async fn cloud_recover(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<CloudRecoverBody>,
) -> Response {
    match sync_service::cloud::recover_cloud(
        &body.cloud_url,
        &body.username,
        &body.recovery_key,
        &body.new_password,
    )
    .await
    {
        Ok(outcome) => {
            let cfg_res = {
                let mut svc = state.sync.lock().unwrap_or_else(|e| e.into_inner());
                svc.save_cloud_session(
                    outcome.cloud_url.clone(),
                    outcome.user_id.clone(),
                    outcome.username.clone(),
                    &outcome.access_token,
                    &outcome.vault_key,
                    outcome.rev,
                )
            };
            match cfg_res {
                Ok(config) => Json(json!({
                    "ok": true,
                    "config": config,
                    "quota": {
                        "quota_bytes": outcome.quota_bytes,
                        "used_bytes": outcome.used_bytes,
                        "snapshot_bytes": outcome.snapshot_bytes,
                        "media_bytes": outcome.media_bytes,
                        "rev": outcome.rev,
                    }
                }))
                .into_response(),
                Err(e) => err_with_code(ErrorCode::Internal, e, StatusCode::INTERNAL_SERVER_ERROR),
            }
        }
        Err(e) => validation(e),
    }
}

pub async fn cloud_logout(State(state): State<Arc<AppState>>) -> Response {
    let res = {
        let mut svc = state.sync.lock().unwrap_or_else(|e| e.into_inner());
        svc.clear_cloud_session()
    };
    match res {
        Ok(config) => Json(json!({ "ok": true, "config": config })).into_response(),
        Err(e) => err_with_code(ErrorCode::Internal, e, StatusCode::INTERNAL_SERVER_ERROR),
    }
}

pub async fn cloud_meta(State(state): State<Arc<AppState>>) -> Response {
    let cfg = state
        .sync
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .config()
        .clone();
    match sync_service::cloud::get_cloud_meta(&cfg).await {
        Ok(meta) => Json(json!({ "ok": true, "meta": meta })).into_response(),
        Err(e) => err_with_code(ErrorCode::Upstream, e, StatusCode::BAD_GATEWAY),
    }
}

pub async fn cloud_clear_media(State(state): State<Arc<AppState>>) -> Response {
    let cfg = state
        .sync
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .config()
        .clone();
    match sync_service::cloud::clear_cloud_media(&cfg).await {
        Ok(res) => Json(json!({ "ok": true, "result": res })).into_response(),
        Err(e) => err_with_code(ErrorCode::Upstream, e, StatusCode::BAD_GATEWAY),
    }
}

pub async fn cloud_run(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<RunSyncBody>,
) -> Response {
    let cfg = match confirmed_config(&state, &body.mode, body.confirmation.as_ref()) {
        Ok(cfg) => cfg,
        Err(e) => return conflict(e),
    };
    let db = state.db.clone();
    let dir = state.config.data_dir.clone();
    let images_dir = state.config.images_dir.clone();
    match sync_service::cloud::run_cloud_sync(
        &db,
        &dir,
        &images_dir,
        &cfg,
        &body.direction,
        &body.mode,
    )
    .await
    {
        Ok((report, new_rev, meta)) => {
            if report.configs_applied {
                reload_memory_configs(&state);
            }
            if let Ok(mut svc) = state.sync.lock() {
                svc.update_cloud_rev(new_rev);
                svc.record_sync_result(report.summary.clone());
            }
            Json(json!({ "ok": true, "report": report, "meta": meta })).into_response()
        }
        Err(e) => err_with_code(ErrorCode::Upstream, e, StatusCode::BAD_GATEWAY),
    }
}
