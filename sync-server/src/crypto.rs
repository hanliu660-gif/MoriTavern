//! 服务端密码学工具（仅处理不可逆认证哈希、防枚举伪盐、短期 Bearer Token 签名）。
//! 服务端永不接触用户的明文主密码、MasterKey、WrapKey 或 VaultKey。

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use ring::digest;
use ring::hmac;
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;
use std::path::Path;

pub const ENCRYPTED_BLOB_MAGIC: &[u8; 8] = b"MORIENC1";
const SERVER_PBKDF2_ITERS: u32 = 100_000;

pub fn random_bytes(len: usize) -> Result<Vec<u8>, String> {
    let rng = SystemRandom::new();
    let mut buf = vec![0u8; len];
    rng.fill(&mut buf)
        .map_err(|_| "系统随机数生成失败".to_string())?;
    Ok(buf)
}

pub fn sha256_hex(data: &[u8]) -> String {
    let d = digest::digest(&digest::SHA256, data);
    hex_encode(d.as_ref())
}

pub fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// 载入或首次生成持久化于 `<data_dir>/jwt.secret` 的 32 字节服务端签名密钥。
/// 随 `/data` 目录整体迁移至新服务器时，现有用户登录态无缝保持。
pub fn load_or_create_secret(data_dir: &Path) -> Result<Vec<u8>, String> {
    std::fs::create_dir_all(data_dir).map_err(|e| format!("创建数据目录失败: {e}"))?;
    let path = data_dir.join("jwt.secret");
    if path.is_file() {
        let raw = std::fs::read_to_string(&path).map_err(|e| format!("读取 jwt.secret 失败: {e}"))?;
        let trimmed = raw.trim();
        if let Ok(decoded) = STANDARD.decode(trimmed) {
            if decoded.len() >= 32 {
                return Ok(decoded);
            }
        }
    }
    let secret = random_bytes(32)?;
    let encoded = STANDARD.encode(&secret);
    std::fs::write(&path, format!("{encoded}\n")).map_err(|e| format!("写入 jwt.secret 失败: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(secret)
}

/// 对客户端传来的不可逆 AuthHash（或 RecoveryAuthHash）在服务端再做一次加盐 PBKDF2。
pub fn hash_verifier(client_hash_b64: &str) -> Result<(String, String), String> {
    let salt = random_bytes(16)?;
    let mut out = [0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(SERVER_PBKDF2_ITERS).unwrap(),
        &salt,
        client_hash_b64.as_bytes(),
        &mut out,
    );
    Ok((STANDARD.encode(&salt), STANDARD.encode(out)))
}

/// 常量时间校验客户端 AuthHash / RecoveryAuthHash。
pub fn verify_verifier(client_hash_b64: &str, salt_b64: &str, expected_b64: &str) -> bool {
    let Ok(salt) = STANDARD.decode(salt_b64.trim()) else {
        return false;
    };
    let Ok(expected) = STANDARD.decode(expected_b64.trim()) else {
        return false;
    };
    pbkdf2::verify(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(SERVER_PBKDF2_ITERS).unwrap(),
        &salt,
        client_hash_b64.as_bytes(),
        &expected,
    )
    .is_ok()
}

/// 防用户名枚举：对不存在的用户名返回基于服务端密钥的确定性 16 字节伪盐。
pub fn fake_kdf_salt(server_secret: &[u8], username: &str) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, server_secret);
    let tag = hmac::sign(&key, format!("mori-fake-salt:{}", username.to_lowercase()).as_bytes());
    STANDARD.encode(&tag.as_ref()[..16])
}

/// 生成人类易读的邀请码（如 `MORI-A7K9-P2XQ-8M4N`，去除易混淆字符 0/O/1/I）。
pub fn generate_invite_code() -> Result<String, String> {
    const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
    let raw = random_bytes(12)?;
    let chars: Vec<char> = raw
        .into_iter()
        .map(|b| ALPHABET[(b as usize) % ALPHABET.len()] as char)
        .collect();
    Ok(format!(
        "MORI-{}-{}-{}",
        chars[0..4].iter().collect::<String>(),
        chars[4..8].iter().collect::<String>(),
        chars[8..12].iter().collect::<String>()
    ))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenClaims {
    pub sub: String,
    pub usr: String,
    pub ver: i64,
    pub exp: i64,
}

pub fn sign_token(
    secret: &[u8],
    user_id: &str,
    username: &str,
    token_version: i64,
    ttl_secs: i64,
) -> Result<String, String> {
    let claims = TokenClaims {
        sub: user_id.to_string(),
        usr: username.to_string(),
        ver: token_version,
        exp: chrono::Utc::now().timestamp() + ttl_secs,
    };
    let payload = serde_json::to_vec(&claims).map_err(|e| e.to_string())?;
    let payload_b64 = URL_SAFE_NO_PAD.encode(payload);
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    let sig = hmac::sign(&key, payload_b64.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(sig.as_ref());
    Ok(format!("{payload_b64}.{sig_b64}"))
}

pub fn verify_token(secret: &[u8], token: &str) -> Result<TokenClaims, String> {
    let mut parts = token.trim().split('.');
    let Some(payload_b64) = parts.next() else {
        return Err("无效登录令牌".into());
    };
    let Some(sig_b64) = parts.next() else {
        return Err("无效登录令牌".into());
    };
    if parts.next().is_some() {
        return Err("无效登录令牌".into());
    }
    let got_sig = URL_SAFE_NO_PAD
        .decode(sig_b64)
        .map_err(|_| "无效登录令牌签名".to_string())?;
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    if hmac::verify(&key, payload_b64.as_bytes(), &got_sig).is_err() {
        return Err("登录令牌校验失败".into());
    }
    let payload = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| "登录令牌解码失败".to_string())?;
    let claims: TokenClaims =
        serde_json::from_slice(&payload).map_err(|_| "登录令牌格式无效".to_string())?;
    if claims.exp < chrono::Utc::now().timestamp() {
        return Err("登录令牌已过期，请重新登录".into());
    }
    Ok(claims)
}

/// 严格校验媒体盲索引 ID（仅允许 64 位小写十六进制，彻底杜绝路径穿越）。
pub fn is_valid_blind_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// 校验上传负载具备 `MORIENC1` 加密容器魔数且长度足以容纳 8B 魔数 + 12B nonce + 16B GCM 标签。
pub fn has_e2ee_envelope(bytes: &[u8]) -> bool {
    bytes.len() >= 36 && &bytes[..8] == ENCRYPTED_BLOB_MAGIC
}
