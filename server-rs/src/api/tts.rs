// 多角色 TTS 语音朗读 HTTP 路由（Phase 3.2）：
//   GET    /api/tts/config
//   PUT    /api/tts/config
//   POST   /api/tts/synthesize
//   GET    /api/tts/cache/{filename}
//   DELETE /api/tts/cache
use crate::api::app_state::AppState;
use crate::api::json_body::JsonBody;
use crate::api::{err_status, internal, not_found, validation};
use crate::services::tts_service::{
    is_valid_cache_filename, mime_for_cache_filename, segment_for_tts, synthesize_segment_to_cache,
    TtsConfig, TtsProviderKind,
};
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use std::sync::Arc;

#[derive(Deserialize)]
pub struct SynthesizeBody {
    pub text: String,
    #[serde(default)]
    pub character_name: Option<String>,
    #[serde(default)]
    pub voice_override: Option<String>,
    #[serde(default)]
    pub dialogue_only: Option<bool>,
}

/// GET /api/tts/config
pub async fn get_config(State(state): State<Arc<AppState>>) -> Response {
    let cfg = state
        .tts
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_public();
    Json(json!({ "ok": true, "config": cfg })).into_response()
}

/// PUT /api/tts/config
pub async fn update_config(
    State(state): State<Arc<AppState>>,
    JsonBody(incoming): JsonBody<TtsConfig>,
) -> Response {
    let res = state
        .tts
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .update(incoming);
    match res {
        Ok(cfg) => Json(json!({ "ok": true, "config": cfg })).into_response(),
        Err(e) => internal(e),
    }
}

/// POST /api/tts/synthesize
pub async fn synthesize(
    State(state): State<Arc<AppState>>,
    JsonBody(body): JsonBody<SynthesizeBody>,
) -> Response {
    if body.text.trim().is_empty() {
        return validation("待朗读文本不能为空");
    }
    let (cfg, cache_dir) = {
        let svc = state.tts.lock().unwrap_or_else(|e| e.into_inner());
        (svc.get(), svc.cache_dir().to_path_buf())
    };
    let segments = segment_for_tts(
        &cfg,
        &body.text,
        body.character_name.as_deref(),
        body.voice_override.as_deref(),
        body.dialogue_only,
    );
    if segments.is_empty() {
        return validation("当前内容没有可朗读的文字");
    }

    if cfg.provider == TtsProviderKind::BrowserTts {
        return Json(json!({
            "ok": true,
            "mode": "browser",
            "segments": segments.into_iter().map(|s| json!({
                "index": s.index,
                "text": s.text,
                "speaker": s.speaker,
                "is_dialogue": s.is_dialogue,
                "voice": s.voice,
                "speed": s.speed,
                "audio_url": null,
                "cached": false,
            })).collect::<Vec<_>>(),
        }))
        .into_response();
    }

    let mut out = Vec::with_capacity(segments.len());
    for seg in segments {
        match synthesize_segment_to_cache(&cache_dir, &cfg, &seg).await {
            Ok((filename, cached)) => {
                out.push(json!({
                    "index": seg.index,
                    "text": seg.text,
                    "speaker": seg.speaker,
                    "is_dialogue": seg.is_dialogue,
                    "voice": seg.voice,
                    "speed": seg.speed,
                    "audio_url": format!("/api/tts/cache/{filename}"),
                    "cached": cached,
                }));
            }
            Err(e) => {
                return err_status(e, StatusCode::BAD_GATEWAY);
            }
        }
    }

    Json(json!({
        "ok": true,
        "mode": "audio",
        "segments": out,
    }))
    .into_response()
}

/// GET /api/tts/cache/{filename}
pub async fn get_cached_audio(
    State(state): State<Arc<AppState>>,
    Path(filename): Path<String>,
) -> Response {
    if !is_valid_cache_filename(&filename) {
        return validation("非法音频缓存文件名");
    }
    let path = {
        let svc = state.tts.lock().unwrap_or_else(|e| e.into_inner());
        svc.cache_dir().join(&filename)
    };
    match tokio::fs::read(&path).await {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, mime_for_cache_filename(&filename)),
                (header::CACHE_CONTROL, "public, max-age=31536000"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => not_found("音频缓存不存在"),
    }
}

/// DELETE /api/tts/cache
pub async fn clear_cache(State(state): State<Arc<AppState>>) -> Response {
    let removed = state
        .tts
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear_cache();
    Json(json!({ "ok": true, "removed": removed })).into_response()
}
