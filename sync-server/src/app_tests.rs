#![cfg(test)]
use super::*;
use crate::crypto::{load_or_create_secret, ENCRYPTED_BLOB_MAGIC};
use axum::body::Body;
use axum::http::Request;
use http_body_util::BodyExt;
use tower::ServiceExt;

fn make_encrypted_blob(payload_len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + 12 + payload_len + 16);
    out.extend_from_slice(ENCRYPTED_BLOB_MAGIC);
    out.extend_from_slice(&[0xAB; 12]);
    out.extend_from_slice(&vec![0x55; payload_len]);
    out.extend_from_slice(&[0xCD; 16]);
    out
}

fn temp_state(cfg: ServerConfig) -> (std::path::PathBuf, Arc<AppState>) {
    let dir = std::env::temp_dir().join(format!("mori-sync-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let store = SyncStore::open(&dir).unwrap();
    let secret = load_or_create_secret(&dir).unwrap();
    (dir, Arc::new(AppState::new(store, secret, cfg)))
}

async fn json_body(resp: Response) -> serde_json::Value {
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn invite_only_quota_conflict_pruning_recovery_and_gc() {
    let cfg = ServerConfig {
        register_mode: RegisterMode::InviteOnly,
        default_quota_bytes: 512,
        max_total_bytes: 4096,
        max_snapshot_bytes: 1024,
        max_media_bytes: 512,
        keep_snapshots: 2,
        token_ttl_secs: 3600,
    };
    let (dir, state) = temp_state(cfg);
    state
        .store
        .create_invite("MORI-TEST-0001", 600, 1, "test")
        .unwrap();
    let app = build_router(state.clone());

    // 1. 缺邀请码注册应被拒绝 (403)
    let bad_reg = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "username": "qianxia",
                        "kdf_salt": "AAAAAAAAAAAAAAAAAAAAAA==",
                        "kdf_iters": 600000,
                        "auth_hash": "auth_hash_placeholder_0123456789abcdef0123456789",
                        "recovery_auth_hash": "rec_hash_placeholder_0123456789abcdef0123456789",
                        "wrapped_vault_key": "wrapped_vault_key_placeholder_0123456789abcdef0123456789"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_reg.status(), StatusCode::FORBIDDEN);

    // 2. 带有效邀请码注册成功并继承 600B 配额
    let reg = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "username": "qianxia",
                        "kdf_salt": "AAAAAAAAAAAAAAAAAAAAAA==",
                        "kdf_iters": 600000,
                        "auth_hash": "auth_hash_placeholder_0123456789abcdef0123456789",
                        "recovery_auth_hash": "rec_hash_placeholder_0123456789abcdef0123456789",
                        "wrapped_vault_key": "wrapped_vault_key_placeholder_0123456789abcdef0123456789",
                        "invite_code": "MORI-TEST-0001"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reg.status(), StatusCode::OK);
    let reg_val = json_body(reg).await;
    assert_eq!(reg_val["quota_bytes"], 600);
    let token = reg_val["access_token"].as_str().unwrap().to_string();
    let user_id = reg_val["user_id"].as_str().unwrap().to_string();

    // 3. 同一邀请码用完后再次注册应失败
    let reuse = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/auth/register")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "username": "seconduser",
                        "kdf_salt": "AAAAAAAAAAAAAAAAAAAAAA==",
                        "kdf_iters": 600000,
                        "auth_hash": "auth_hash_placeholder_0123456789abcdef0123456789",
                        "recovery_auth_hash": "rec_hash_placeholder_0123456789abcdef0123456789",
                        "wrapped_vault_key": "wrapped_vault_key_placeholder_0123456789abcdef0123456789",
                        "invite_code": "MORI-TEST-0001"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(reuse.status(), StatusCode::FORBIDDEN);

    // 4. 明文快照应被服务端拒绝 (400)
    let plain_put = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/v1/vault/snapshot")
                .header("authorization", format!("Bearer {token}"))
                .header("if-match", "0")
                .body(Body::from(b"plaintext json not allowed at all 1234567890".to_vec()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(plain_put.status(), StatusCode::BAD_REQUEST);

    // 5. 连续提交 3 代密文快照，验证第 1 代被自动裁剪（只留 rev 2 & 3）
    for rev in 0..3u64 {
        let blob = make_encrypted_blob(100);
        let put = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/v1/vault/snapshot")
                    .header("authorization", format!("Bearer {token}"))
                    .header("if-match", rev.to_string())
                    .body(Body::from(blob))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(put.status(), StatusCode::OK);
    }
    assert!(!state.store.snapshot_path(&user_id, 1).exists());
    assert!(state.store.snapshot_path(&user_id, 2).exists());
    assert!(state.store.snapshot_path(&user_id, 3).exists());

    // 6. If-Match 乐观锁冲突返回 409
    let conflict = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/v1/vault/snapshot")
                .header("authorization", format!("Bearer {token}"))
                .header("if-match", "1")
                .body(Body::from(make_encrypted_blob(50)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(conflict.status(), StatusCode::CONFLICT);

    // 7. 上传媒体成功 + 超配额拦截 (413) + 清空媒体释放配额
    let bid1 = "a".repeat(64);
    let bid2 = "b".repeat(64);
    let m1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/v1/vault/media/{bid1}"))
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(make_encrypted_blob(200))) // 236B; total = 136 + 236 = 372 <= 600
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(m1.status(), StatusCode::OK);

    let m2_over = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/v1/vault/media/{bid2}"))
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(make_encrypted_blob(300))) // 336B; 372 + 336 = 708 > 600
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(m2_over.status(), StatusCode::PAYLOAD_TOO_LARGE);

    let cleared = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/v1/vault/media")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(cleared.status(), StatusCode::OK);
    let clear_val = json_body(cleared).await;
    assert_eq!(clear_val["deleted_count"], 1);
    assert_eq!(clear_val["used_bytes"], 136);

    // 8. 恢复密钥改密后，旧令牌失效、新令牌生效
    let rec = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/auth/recover")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "username": "qianxia",
                        "recovery_auth_hash": "rec_hash_placeholder_0123456789abcdef0123456789",
                        "new_kdf_salt": "BBBBBBBBBBBBBBBBBBBBBB==",
                        "new_kdf_iters": 600000,
                        "new_auth_hash": "new_auth_hash_placeholder_0123456789abcdef0123456789",
                        "new_wrapped_vault_key": "new_wrapped_vault_key_0123456789abcdef0123456789012345"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rec.status(), StatusCode::OK);
    let rec_val = json_body(rec).await;
    let new_token = rec_val["access_token"].as_str().unwrap().to_string();

    let old_meta = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/v1/vault/meta")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(old_meta.status(), StatusCode::UNAUTHORIZED);

    let new_meta = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/v1/vault/meta")
                .header("authorization", format!("Bearer {new_token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(new_meta.status(), StatusCode::OK);

    let _ = std::fs::remove_dir_all(&dir);
}
