//! 客户端零知识端到端加密（E2EE）内核（基于 `ring 0.17`：PBKDF2 + HKDF + AES-256-GCM + HMAC）。
//!
//! 统一密文容器格式 `MORIENC1`：
//! `b"MORIENC1"` (8B) || `nonce` (12B 随机) || `AES-256-GCM(key, nonce, aad, plaintext)` (含 16B 认证标签)

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::hkdf;
use ring::hmac;
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use std::num::NonZeroU32;

pub const MORI_E2EE_MAGIC: &[u8; 8] = b"MORIENC1";
pub const DEFAULT_KDF_ITERS: u32 = 600_000;
const WEBDAV_KDF_ITERS: u32 = 200_000;
const WRAP_AAD: &[u8] = b"mori-wrap-vault-key-v1";

pub struct DerivedMasterKeys {
    pub auth_hash_b64: String,
    pub wrap_key: [u8; 32],
}

struct Len32;

impl hkdf::KeyType for Len32 {
    fn len(&self) -> usize {
        32
    }
}

fn hkdf_derive_32(ikm: &[u8], info: &[u8]) -> [u8; 32] {
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, b"mori-e2ee-hkdf-v1");
    let prk = salt.extract(ikm);
    let info_slices = [info];
    let mut out = [0u8; 32];
    if let Ok(okm) = prk.expand(&info_slices, Len32) {
        let _ = okm.fill(&mut out);
    }
    out
}

pub fn generate_kdf_salt() -> Result<String, String> {
    let rng = SystemRandom::new();
    let mut salt = [0u8; 16];
    rng.fill(&mut salt)
        .map_err(|_| "随机数生成失败".to_string())?;
    Ok(STANDARD.encode(salt))
}

pub fn generate_vault_key() -> Result<[u8; 32], String> {
    let rng = SystemRandom::new();
    let mut key = [0u8; 32];
    rng.fill(&mut key)
        .map_err(|_| "生成主数据密钥失败".to_string())?;
    Ok(key)
}

/// 从用户主密码 + 服务端盐值本地派生不可逆 AuthHash 与 WrapKey。
/// 服务端永远无法得知明文主密码、MasterKey、WrapKey 或 VaultKey。
pub fn derive_master_keys(
    password: &str,
    kdf_salt_b64: &str,
    iters: u32,
) -> Result<DerivedMasterKeys, String> {
    if password.len() < 6 {
        return Err("主密码长度至少 6 位".into());
    }
    let salt = STANDARD
        .decode(kdf_salt_b64.trim())
        .map_err(|_| "kdf_salt 解码失败".to_string())?;
    if salt.len() < 12 {
        return Err("kdf_salt 长度无效".into());
    }
    let nz = NonZeroU32::new(iters.clamp(100_000, 2_000_000)).unwrap_or(NonZeroU32::MIN);
    let mut master = [0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        nz,
        &salt,
        password.as_bytes(),
        &mut master,
    );
    let auth_bytes = hkdf_derive_32(&master, b"mori-auth-v1");
    let wrap_key = hkdf_derive_32(&master, b"mori-wrap-v1");
    Ok(DerivedMasterKeys {
        auth_hash_b64: STANDARD.encode(auth_bytes),
        wrap_key,
    })
}

/// 从 VaultKey 单向派生恢复鉴权哈希（仅用于忘记密码时向服务端证明拥有恢复密钥，服务端无法反推 VaultKey）。
pub fn derive_recovery_auth_hash(vault_key: &[u8; 32]) -> String {
    STANDARD.encode(hkdf_derive_32(vault_key, b"mori-recovery-auth-v1"))
}

/// 为 WebDAV 端到端加密口令派生 32 字节密钥（不依赖 URL，便于更换网盘域名后平滑解密）。
pub fn derive_webdav_passphrase_key(passphrase: &str) -> Result<[u8; 32], String> {
    let trimmed = passphrase.trim();
    if trimmed.len() < 4 {
        return Err("WebDAV 端到端加密口令至少 4 位".into());
    }
    let mut key = [0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(WEBDAV_KDF_ITERS).unwrap_or(NonZeroU32::MIN),
        b"mori-webdav-e2ee-v1-salt",
        trimmed.as_bytes(),
        &mut key,
    );
    Ok(key)
}

pub fn wrap_vault_key(wrap_key: &[u8; 32], vault_key: &[u8; 32]) -> Result<String, String> {
    let enc = encrypt_blob(wrap_key, WRAP_AAD, vault_key)?;
    Ok(STANDARD.encode(enc))
}

pub fn unwrap_vault_key(wrap_key: &[u8; 32], wrapped_b64: &str) -> Result<[u8; 32], String> {
    let raw = STANDARD
        .decode(wrapped_b64.trim())
        .map_err(|_| "云端密钥包裹格式无效".to_string())?;
    let plain = decrypt_blob(wrap_key, WRAP_AAD, &raw)
        .map_err(|_| "主密码解密本地密钥失败，请核对主密码是否正确".to_string())?;
    if plain.len() != 32 {
        return Err("解包后的 VaultKey 长度无效".into());
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&plain);
    Ok(out)
}

pub fn is_encrypted_blob(data: &[u8]) -> bool {
    data.len() >= 36 && &data[..8] == MORI_E2EE_MAGIC
}

pub fn encrypt_blob(vault_key: &[u8; 32], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let rng = SystemRandom::new();
    let mut nonce_bytes = [0u8; 12];
    rng.fill(&mut nonce_bytes)
        .map_err(|_| "生成加密随机数失败".to_string())?;
    let unbound = UnboundKey::new(&AES_256_GCM, vault_key).map_err(|_| "初始化加密密钥失败")?;
    let key = LessSafeKey::new(unbound);
    let mut in_out = plaintext.to_vec();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce_bytes),
        Aad::from(aad),
        &mut in_out,
    )
    .map_err(|_| "AES-256-GCM 加密失败".to_string())?;

    let mut out = Vec::with_capacity(8 + 12 + in_out.len());
    out.extend_from_slice(MORI_E2EE_MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&in_out);
    Ok(out)
}

pub fn decrypt_blob(vault_key: &[u8; 32], aad: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
    if !is_encrypted_blob(data) {
        return Err("数据缺少 MORIENC1 端到端加密头".into());
    }
    let mut nonce_bytes = [0u8; 12];
    nonce_bytes.copy_from_slice(&data[8..20]);
    let mut buf = data[20..].to_vec();
    let unbound = UnboundKey::new(&AES_256_GCM, vault_key).map_err(|_| "初始化解密密钥失败")?;
    let key = LessSafeKey::new(unbound);
    let plain = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(aad),
            &mut buf,
        )
        .map_err(|_| "密文解密或完整性校验失败（密钥不匹配或密文已被篡改）".to_string())?;
    Ok(plain.to_vec())
}

/// 生成反指纹媒体盲索引 ID（64 位小写十六进制）：
/// 同一用户多设备对同一图片生成相同 ID 以精准去重，但服务端无法跨用户比对是否存了同一角色卡图片。
pub fn blind_media_id(vault_key: &[u8; 32], plaintext_sha256: &str) -> String {
    let idx_key = hkdf_derive_32(vault_key, b"mori-media-idx-v1");
    let key = hmac::Key::new(hmac::HMAC_SHA256, &idx_key);
    let tag = hmac::sign(
        &key,
        plaintext_sha256.trim().to_ascii_lowercase().as_bytes(),
    );
    let mut out = String::with_capacity(64);
    for b in tag.as_ref() {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

const B32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// 将 32 字节 VaultKey 编码为人类易读分组恢复密钥：`MORI-XXXX-XXXX-...`（共 13 组 4 字符 Base32）。
pub fn encode_recovery_key(vault_key: &[u8; 32]) -> String {
    let mut chars = String::with_capacity(52);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for &b in vault_key {
        buf = (buf << 8) | (b as u32);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let idx = ((buf >> bits) & 0x1f) as usize;
            chars.push(B32_ALPHABET[idx] as char);
        }
    }
    if bits > 0 {
        let idx = ((buf << (5 - bits)) & 0x1f) as usize;
        chars.push(B32_ALPHABET[idx] as char);
    }
    let mut grouped = String::from("MORI");
    for chunk in chars.as_bytes().chunks(4) {
        grouped.push('-');
        grouped.push_str(std::str::from_utf8(chunk).unwrap_or(""));
    }
    grouped
}

/// 解码恢复密钥（忽略大小写、空格与连字符，兼容带或不带 `MORI-` 前缀）。
pub fn decode_recovery_key(raw: &str) -> Result<[u8; 32], String> {
    let upper: String = raw
        .trim()
        .to_ascii_uppercase()
        .chars()
        .filter(|c| !matches!(c, '-' | ' ' | '\t' | '\n' | '\r'))
        .collect();
    let body = upper.strip_prefix("MORI").unwrap_or(&upper);
    if body.len() != 52 {
        return Err("恢复密钥长度不正确，请核对完整粘贴（应以 MORI- 开头）".into());
    }
    let mut out = Vec::with_capacity(32);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for ch in body.bytes() {
        let val = match ch {
            b'A'..=b'Z' => (ch - b'A') as u32,
            b'2'..=b'7' => (ch - b'2' + 26) as u32,
            _ => return Err("恢复密钥包含非法字符".into()),
        };
        buf = (buf << 5) | val;
        bits += 5;
        while bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    if out.len() != 32 {
        return Err("恢复密钥解码失败".into());
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&out);
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_derivation_wrap_recovery_and_tamper_detection() {
        let salt = generate_kdf_salt().unwrap();
        let vk = generate_vault_key().unwrap();
        let derived = derive_master_keys("MoriSecret#2026", &salt, 100_000).unwrap();

        let wrapped = wrap_vault_key(&derived.wrap_key, &vk).unwrap();
        let unwrapped = unwrap_vault_key(&derived.wrap_key, &wrapped).unwrap();
        assert_eq!(vk, unwrapped);

        // 错误密码无法解包 VaultKey
        let wrong = derive_master_keys("WrongPassword!", &salt, 100_000).unwrap();
        assert!(unwrap_vault_key(&wrong.wrap_key, &wrapped).is_err());

        // Recovery Key 编码/解码往返（大小写与空格无关）
        let rk = encode_recovery_key(&vk);
        assert!(rk.starts_with("MORI-"));
        assert_eq!(decode_recovery_key(&rk.to_lowercase()).unwrap(), vk);
        assert_eq!(decode_recovery_key(&rk.replace('-', " ")).unwrap(), vk);

        // 密文加密/解密与 AAD/篡改检测
        let plain = b"hello zero-knowledge moritavern";
        let cipher = encrypt_blob(&vk, b"snapshot:v1", plain).unwrap();
        assert!(is_encrypted_blob(&cipher));
        assert_eq!(decrypt_blob(&vk, b"snapshot:v1", &cipher).unwrap(), plain);
        assert!(decrypt_blob(&vk, b"snapshot:v2", &cipher).is_err());

        let mut tampered = cipher.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xff;
        assert!(decrypt_blob(&vk, b"snapshot:v1", &tampered).is_err());

        // 盲索引稳定且跨用户隔离
        let vk2 = generate_vault_key().unwrap();
        let sha = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let b1 = blind_media_id(&vk, sha);
        let b1_again = blind_media_id(&vk, sha);
        let b2 = blind_media_id(&vk2, sha);
        assert_eq!(b1.len(), 64);
        assert_eq!(b1, b1_again);
        assert_ne!(b1, b2);
    }
}
