// 敏感值静态加密:API Key 等凭据不再以明文落盘 data/settings.json。
//
// Windows:使用 DPAPI(CryptProtectData / CryptUnprotectData,CRYPTPROTECT_LOCAL_MACHINE 未设置,
// 即绑定当前用户账户)。密文经 base64 后以 `enc:v1:` 前缀写入 JSON,只有同一 Windows 用户
// 能解密;拷走 settings.json 到别的账户/机器无法还原。
// Android:使用 AndroidKeyStore 的 AES-256-GCM(经 JNI 调 Kotlin KeystoreBridge,见
// services/keystore_android.rs)。密钥由系统生成且不可导出,密文同样带 `enc:v1:` 前缀。
// macOS / iOS:优先由 Apple Keychain(service="io.moritavern.client", account="master-key-v1")
// 托管 32 字节主密钥并做 AES-256-GCM 封装;若 Keychain 不可用(如无头 CI/未签名构建),
// 降级为数据目录下 `0600` 权限 `.mori-master.key`。
// Linux / OHOS:数据目录下原子创建 `0600` 权限 `.mori-master.key` 作为 32 字节主密钥,
// 使用 AES-256-GCM 封装为 `enc:v1:`。
// 其它平台或主密钥初始化失败时:默认拒绝持久化非空凭据。仅当显式设置
// `KEDAI_ALLOW_INSECURE_PLAINTEXT_SECRETS=1` 时,才允许带 `plain:v1:` 前缀明文落盘。
//
// 兼容性:load 时无前缀的值视为旧版明文,原样读取并在下次 save 时尝试迁移。
// 无安全存储且未显式 opt-in 时迁移会返回明确错误,不会覆盖原文件。

/// 密文前缀(DPAPI / Android Keystore / Unix AES-256-GCM 共用同一前缀:
/// 都是「本机可解、外拷不可解」,存储格式对上层无差异,避免迁移逻辑分叉)
const ENC_PREFIX: &str = "enc:v1:";
/// 明文前缀(无加密后端或降级场景显式标记,区别于旧版无前缀明文)
const PLAIN_PREFIX: &str = "plain:v1:";

/// 加密敏感值用于持久化:空串保持空串(表示「未配置」,不加密以便 is_empty 判断)。
/// Windows 必须成功使用 DPAPI;Android 必须成功使用 Keystore;Unix 非 Android 使用 AES-256-GCM 封装。
pub fn protect(plain: &str) -> Result<String, String> {
    if plain.is_empty() {
        return Ok(String::new());
    }
    #[cfg(windows)]
    {
        let blob = win::protect(plain.as_bytes())?;
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD.encode(blob);
        Ok(format!("{ENC_PREFIX}{b64}"))
    }
    #[cfg(target_os = "android")]
    {
        // KeystoreBridge 自行处理 base64(格式为 IV长度+IV+密文),此处直接取返回值
        let b64 = crate::services::keystore_android::encrypt(plain)?;
        Ok(format!("{ENC_PREFIX}{b64}"))
    }
    #[cfg(all(unix, not(target_os = "android")))]
    {
        match unix_store::protect(plain) {
            Ok(stored) => Ok(stored),
            Err(err) => {
                if std::env::var("KEDAI_ALLOW_INSECURE_PLAINTEXT_SECRETS").as_deref() == Ok("1") {
                    eprintln!(
                        "[secret_store] 警告:主密钥获取失败({err}),已显式允许明文持久化 API Key"
                    );
                    return Ok(format!("{PLAIN_PREFIX}{plain}"));
                }
                Err(format!(
                    "安全凭据主密钥不可用({err}),拒绝持久化明文 API Key;如已理解风险,可显式设置 KEDAI_ALLOW_INSECURE_PLAINTEXT_SECRETS=1"
                ))
            }
        }
    }
    #[cfg(not(any(windows, unix)))]
    {
        if std::env::var("KEDAI_ALLOW_INSECURE_PLAINTEXT_SECRETS").as_deref() == Ok("1") {
            eprintln!("[secret_store] 警告:已显式允许明文持久化 API Key");
            return Ok(format!("{PLAIN_PREFIX}{plain}"));
        }
        Err("当前平台未配置安全凭据存储,拒绝持久化明文 API Key;如已理解风险,可显式设置 KEDAI_ALLOW_INSECURE_PLAINTEXT_SECRETS=1".to_string())
    }
}

/// 解密持久化的敏感值:
/// - `enc:v1:` → DPAPI(Windows) / Android Keystore(Android) / AES-256-GCM(Unix 非 Android)解密;
///   失败返回空串,视为未配置,避免把密文当 Key 发给上游
/// - `plain:v1:` → 去前缀
/// - 其他(含空串)→ 旧版明文,原样返回
pub fn unprotect(stored: &str) -> String {
    if stored.is_empty() {
        return String::new();
    }
    if let Some(b64) = stored.strip_prefix(ENC_PREFIX) {
        #[cfg(windows)]
        {
            use base64::Engine;
            match base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
                Ok(blob) => match win::unprotect(&blob) {
                    Ok(bytes) => return String::from_utf8_lossy(&bytes).into_owned(),
                    Err(e) => {
                        eprintln!("[secret_store] DPAPI 解密失败(换用户/换机器?请在设置页重填 API Key):{e}");
                        return String::new();
                    }
                },
                Err(e) => {
                    eprintln!("[secret_store] 密文 base64 解析失败:{e}");
                    return String::new();
                }
            }
        }
        #[cfg(target_os = "android")]
        {
            return match crate::services::keystore_android::decrypt(b64.trim()) {
                Ok(plain) => plain,
                Err(e) => {
                    // 换设备/重装应用后 Keystore 中的密钥不再存在,旧密文无法解开
                    eprintln!("[secret_store] Android Keystore 解密失败(换设备或重装应用?请在设置页重填 API Key):{e}");
                    String::new()
                }
            };
        }
        #[cfg(all(unix, not(target_os = "android")))]
        {
            use base64::Engine;
            match base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
                Ok(blob) => match unix_store::unprotect_bytes(&blob) {
                    Ok(bytes) => return String::from_utf8_lossy(&bytes).into_owned(),
                    Err(e) => {
                        eprintln!("[secret_store] AES-256-GCM 解密失败(密钥变更或密文损坏?请在设置页重填 API Key):{e}");
                        return String::new();
                    }
                },
                Err(e) => {
                    eprintln!("[secret_store] 密文 base64 解析失败:{e}");
                    return String::new();
                }
            }
        }
        #[cfg(not(any(windows, unix)))]
        {
            let _ = b64;
            eprintln!(
                "[secret_store] 当前平台无安全凭据存储,无法解密 enc:v1 值;请在设置页重填 API Key"
            );
            return String::new();
        }
    }
    if let Some(rest) = stored.strip_prefix(PLAIN_PREFIX) {
        return rest.to_string();
    }
    // 旧版无前缀明文:原样读取,下次保存自动升级为密文
    stored.to_string()
}

/// 是否为已加密形式(用于判断旧配置是否需要升级)
pub fn is_protected(stored: &str) -> bool {
    stored.starts_with(ENC_PREFIX)
}

#[cfg(any(all(unix, not(target_os = "android")), test))]
mod aes_gcm_envelope {
    use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
    use ring::rand::{SecureRandom, SystemRandom};

    pub(crate) const KEY_LEN: usize = 32;
    const TAG_LEN: usize = 16;

    /// 生成 32 字节密码学安全随机主密钥
    pub(crate) fn generate_key() -> Result<[u8; KEY_LEN], String> {
        let mut key = [0u8; KEY_LEN];
        SystemRandom::new()
            .fill(&mut key)
            .map_err(|_| "生成随机主密钥失败".to_string())?;
        Ok(key)
    }

    /// AES-256-GCM 封装:输出 `[12-byte random nonce][ciphertext + 16-byte GCM tag]`
    pub(crate) fn seal(key: &[u8; KEY_LEN], plaintext: &[u8]) -> Result<Vec<u8>, String> {
        let mut nonce_bytes = [0u8; NONCE_LEN];
        SystemRandom::new()
            .fill(&mut nonce_bytes)
            .map_err(|_| "生成 AES-GCM 随机 nonce 失败".to_string())?;

        let unbound = UnboundKey::new(&AES_256_GCM, key)
            .map_err(|_| "初始化 AES-256-GCM 密钥失败".to_string())?;
        let less_safe_key = LessSafeKey::new(unbound);

        let mut in_out = plaintext.to_vec();
        less_safe_key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::empty(),
                &mut in_out,
            )
            .map_err(|_| "AES-256-GCM 加密失败".to_string())?;

        let mut out = Vec::with_capacity(NONCE_LEN + in_out.len());
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&in_out);
        Ok(out)
    }

    /// AES-256-GCM 解封:校验最小长度(12B nonce + 16B tag)与认证标签
    pub(crate) fn open(key: &[u8; KEY_LEN], payload: &[u8]) -> Result<Vec<u8>, String> {
        if payload.len() < NONCE_LEN + TAG_LEN {
            return Err("密文长度不足或已截断".to_string());
        }
        let (nonce_slice, cipher_and_tag) = payload.split_at(NONCE_LEN);
        let nonce_bytes: [u8; NONCE_LEN] = nonce_slice
            .try_into()
            .map_err(|_| "密文 nonce 长度无效".to_string())?;

        let unbound = UnboundKey::new(&AES_256_GCM, key)
            .map_err(|_| "初始化 AES-256-GCM 密钥失败".to_string())?;
        let less_safe_key = LessSafeKey::new(unbound);

        let mut in_out = cipher_and_tag.to_vec();
        let plain = less_safe_key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::empty(),
                &mut in_out,
            )
            .map_err(|_| "AES-256-GCM 认证解密失败".to_string())?;
        Ok(plain.to_vec())
    }
}

#[cfg(all(unix, not(target_os = "android")))]
mod unix_store {
    use super::aes_gcm_envelope::{self, KEY_LEN};
    use base64::Engine;
    use std::fs::{OpenOptions, Permissions};
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    const MASTER_KEY_FILE: &str = ".mori-master.key";
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const KEYCHAIN_SERVICE: &str = "io.moritavern.client";
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const KEYCHAIN_ACCOUNT: &str = "master-key-v1";
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

    static MASTER_KEY_CACHE: Mutex<Option<[u8; KEY_LEN]>> = Mutex::new(None);

    pub(crate) fn resolve_master_key_dir() -> PathBuf {
        if let Some(dir) = std::env::var_os("DATA_DIR").filter(|v| !v.is_empty()) {
            return PathBuf::from(dir);
        }
        if let Some(root) = std::env::var_os("KEDAI_DATA_ROOT").filter(|v| !v.is_empty()) {
            return PathBuf::from(root).join("data");
        }
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            return PathBuf::from(xdg)
                .join("io.moritavern.client")
                .join("data");
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            #[cfg(target_os = "macos")]
            {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("io.moritavern.client")
                    .join("data");
            }
            #[cfg(not(target_os = "macos"))]
            {
                return PathBuf::from(home)
                    .join(".local")
                    .join("share")
                    .join("io.moritavern.client")
                    .join("data");
            }
        }
        std::env::temp_dir().join("io.moritavern.client")
    }

    fn parse_key_bytes(bytes: &[u8], source: &str) -> Result<[u8; KEY_LEN], String> {
        if bytes.len() != KEY_LEN {
            return Err(format!(
                "主密钥长度非法({source}: 期望 {KEY_LEN} 字节, 实际 {} 字节)",
                bytes.len()
            ));
        }
        let mut key = [0u8; KEY_LEN];
        key.copy_from_slice(bytes);
        Ok(key)
    }

    pub(crate) fn read_existing_key_file(path: &Path) -> Result<Option<[u8; KEY_LEN]>, String> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(Some(parse_key_bytes(&bytes, &path.display().to_string())?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("读取主密钥文件失败({}): {e}", path.display())),
        }
    }

    pub(crate) fn load_or_create_key_file(path: &Path) -> Result<[u8; KEY_LEN], String> {
        if let Some(existing) = read_existing_key_file(path)? {
            return Ok(existing);
        }
        let parent = path
            .parent()
            .ok_or_else(|| format!("主密钥路径缺少父目录({})", path.display()))?;
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("创建主密钥目录失败({}): {e}", parent.display()))?;

        let key = aes_gcm_envelope::generate_key()?;
        let suffix_bytes = aes_gcm_envelope::generate_key()?;
        let mut suffix_hex = String::with_capacity(16);
        for b in &suffix_bytes[..8] {
            use std::fmt::Write;
            let _ = write!(&mut suffix_hex, "{b:02x}");
        }
        let tmp_name = format!(".mori-master.key.{}.{}.tmp", std::process::id(), suffix_hex);
        let tmp_path = parent.join(tmp_name);

        let write_result = (|| -> std::io::Result<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp_path)?;
            file.write_all(&key)?;
            file.flush()?;
            file.sync_all()?;
            std::fs::set_permissions(&tmp_path, Permissions::from_mode(0o600))?;
            Ok(())
        })();
        if let Err(e) = write_result {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!("写入临时主密钥文件失败({}): {e}", tmp_path.display()));
        }

        match std::fs::hard_link(&tmp_path, path) {
            Ok(()) => {
                let _ = std::fs::remove_file(&tmp_path);
                Ok(key)
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let _ = std::fs::remove_file(&tmp_path);
                read_existing_key_file(path)?
                    .ok_or_else(|| format!("并发创建后读取主密钥文件失败({})", path.display()))
            }
            Err(_) => {
                // 部分文件系统(如 FUSE/虚拟挂载)不支持 hard_link,回退 POSIX 原子 rename
                if let Err(rename_err) = std::fs::rename(&tmp_path, path) {
                    let _ = std::fs::remove_file(&tmp_path);
                    return Err(format!(
                        "持久化主密钥文件失败({}): {rename_err}",
                        path.display()
                    ));
                }
                Ok(key)
            }
        }
    }

    #[cfg(any(target_os = "macos", target_os = "ios"))]
    fn read_keychain_key() -> Result<Option<[u8; KEY_LEN]>, String> {
        match security_framework::passwords::get_generic_password(
            KEYCHAIN_SERVICE,
            KEYCHAIN_ACCOUNT,
        ) {
            Ok(bytes) => Ok(Some(parse_key_bytes(&bytes, "Apple Keychain")?)),
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
            Err(e) => Err(format!("Apple Keychain 读取失败(code {}): {e}", e.code())),
        }
    }

    #[cfg(any(target_os = "macos", target_os = "ios"))]
    pub(crate) fn resolve_or_create_key_in_dir(dir: &Path) -> Result<[u8; KEY_LEN], String> {
        let key_path = dir.join(MASTER_KEY_FILE);
        match read_keychain_key() {
            Ok(Some(key)) => return Ok(key),
            Ok(None) => {
                let candidate = match read_existing_key_file(&key_path) {
                    Ok(Some(disk_key)) => disk_key,
                    _ => aes_gcm_envelope::generate_key()?,
                };
                match security_framework::passwords::set_generic_password(
                    KEYCHAIN_SERVICE,
                    KEYCHAIN_ACCOUNT,
                    &candidate,
                ) {
                    Ok(()) => return Ok(candidate),
                    Err(e) => {
                        eprintln!(
                            "[secret_store] Apple Keychain 写入不可用(code {}): {e}, 降级使用本地 0600 主密钥文件",
                            e.code()
                        );
                    }
                }
            }
            Err(e) => {
                eprintln!("[secret_store] {e}, 降级使用本地 0600 主密钥文件");
            }
        }
        load_or_create_key_file(&key_path)
    }

    #[cfg(any(target_os = "macos", target_os = "ios"))]
    fn resolve_existing_key_in_dir(dir: &Path) -> Result<Option<[u8; KEY_LEN]>, String> {
        if let Ok(Some(key)) = read_keychain_key() {
            return Ok(Some(key));
        }
        read_existing_key_file(&dir.join(MASTER_KEY_FILE))
    }

    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    pub(crate) fn resolve_or_create_key_in_dir(dir: &Path) -> Result<[u8; KEY_LEN], String> {
        load_or_create_key_file(&dir.join(MASTER_KEY_FILE))
    }

    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    fn resolve_existing_key_in_dir(dir: &Path) -> Result<Option<[u8; KEY_LEN]>, String> {
        read_existing_key_file(&dir.join(MASTER_KEY_FILE))
    }

    fn get_or_init_master_key() -> Result<[u8; KEY_LEN], String> {
        let mut guard = MASTER_KEY_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(key) = *guard {
            return Ok(key);
        }
        let dir = resolve_master_key_dir();
        let key = resolve_or_create_key_in_dir(&dir)?;
        *guard = Some(key);
        Ok(key)
    }

    fn get_existing_master_key() -> Result<Option<[u8; KEY_LEN]>, String> {
        let mut guard = MASTER_KEY_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(key) = *guard {
            return Ok(Some(key));
        }
        let dir = resolve_master_key_dir();
        if let Some(key) = resolve_existing_key_in_dir(&dir)? {
            *guard = Some(key);
            return Ok(Some(key));
        }
        Ok(None)
    }

    pub(crate) fn protect(plain: &str) -> Result<String, String> {
        let key = get_or_init_master_key()?;
        let sealed = aes_gcm_envelope::seal(&key, plain.as_bytes())?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(sealed);
        Ok(format!("{}{b64}", super::ENC_PREFIX))
    }

    pub(crate) fn unprotect_bytes(blob: &[u8]) -> Result<Vec<u8>, String> {
        let key = get_existing_master_key()?
            .ok_or_else(|| "未找到本机主密钥,无法解密历史密文".to_string())?;
        aes_gcm_envelope::open(&key, blob)
    }
}

#[cfg(windows)]
mod win {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB,
    };

    /// DPAPI 加密(绑定当前 Windows 用户)
    pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        // SAFETY: input 指向本调用存活的 data;output 由 API 分配,随后拷出并 LocalFree。
        let ok = unsafe {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(format!("CryptProtectData 失败(code {})", last_error()));
        }
        Ok(take_blob(&mut output))
    }

    /// DPAPI 解密
    pub fn unprotect(blob: &[u8]) -> Result<Vec<u8>, String> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: blob.len() as u32,
            pbData: blob.as_ptr() as *mut u8,
        };
        let mut output = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        // SAFETY: 同 protect。
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(format!("CryptUnprotectData 失败(code {})", last_error()));
        }
        Ok(take_blob(&mut output))
    }

    /// 拷出 API 分配的缓冲并释放,避免内存泄漏
    fn take_blob(blob: &mut CRYPT_INTEGER_BLOB) -> Vec<u8> {
        // SAFETY: API 成功时 pbData 指向 cbData 字节的有效缓冲。
        let out = unsafe { std::slice::from_raw_parts(blob.pbData, blob.cbData as usize).to_vec() };
        // SAFETY: DPAPI 输出缓冲须用 LocalFree 释放。
        unsafe {
            LocalFree(blob.pbData as *mut _);
        }
        blob.pbData = std::ptr::null_mut();
        blob.cbData = 0;
        out
    }

    fn last_error() -> u32 {
        // SAFETY: 无参数只读调用。
        unsafe { windows_sys::Win32::Foundation::GetLastError() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 加解密往返:非空值加密后带前缀、可还原原文
    #[cfg(windows)]
    #[test]
    fn protect_unprotect_roundtrip() {
        let key = "sk-abcdef1234567890";
        let stored = protect(key).expect("Windows DPAPI 加密应成功");
        assert_ne!(stored, key, "持久化值不应等于明文");
        assert!(!stored.contains(key), "持久化值不应包含明文片段");
        assert_eq!(unprotect(&stored), key, "解密应还原原文");
    }

    /// Windows 下应真正走 DPAPI(带 enc:v1: 前缀)
    #[cfg(windows)]
    #[test]
    fn windows_uses_dpapi_prefix() {
        let stored = protect("sk-test").expect("Windows DPAPI 加密应成功");
        assert!(
            is_protected(&stored),
            "Windows 应产生 enc:v1: 密文: {stored}"
        );
    }

    /// Unix 非 Android(macOS/Linux/iOS/OHOS)加解密往返并生成 enc:v1: 密文
    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn unix_protect_unprotect_roundtrip_uses_enc_prefix() {
        let mut temp_data_dir = None;
        if std::env::var_os("DATA_DIR").is_none() && std::env::var_os("KEDAI_DATA_ROOT").is_none() {
            let suffix = aes_gcm_envelope::generate_key().unwrap();
            let dir = std::env::temp_dir().join(format!(
                "mori-secret-roundtrip-{}-{:02x}{:02x}{:02x}{:02x}",
                std::process::id(),
                suffix[0],
                suffix[1],
                suffix[2],
                suffix[3]
            ));
            std::env::set_var("DATA_DIR", &dir);
            temp_data_dir = Some(dir);
        }
        let key = "sk-unix-cross-platform-987654";
        let stored = protect(key).expect("Unix AES-256-GCM 加密应成功");
        assert!(
            is_protected(&stored),
            "Unix 应产生 enc:v1: 密文: {stored}"
        );
        assert_ne!(stored, key);
        assert!(!stored.contains(key));
        assert_eq!(unprotect(&stored), key);
        if let Some(dir) = temp_data_dir {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    /// Unix 本地 0600 主密钥文件原子创建、权限检查与幂等读取
    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn unix_key_file_is_atomic_0600_and_stable() {
        use std::os::unix::fs::PermissionsExt;
        let suffix = aes_gcm_envelope::generate_key().unwrap();
        let dir = std::env::temp_dir().join(format!(
            "mori-secret-test-{}-{:02x}{:02x}{:02x}{:02x}",
            std::process::id(),
            suffix[0],
            suffix[1],
            suffix[2],
            suffix[3]
        ));
        let key_path = dir.join(".mori-master.key");
        let k1 = unix_store::load_or_create_key_file(&key_path).expect("应创建 32 字节主密钥");
        let mode = std::fs::metadata(&key_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "主密钥文件权限必须为 0600");
        let k2 = unix_store::load_or_create_key_file(&key_path).expect("重复读取应返回同一密钥");
        assert_eq!(k1, k2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// AES-256-GCM 封装往返、随机 nonce 唯一性、防篡改、错密钥与截断拒绝(全平台可测,含 Windows)
    #[test]
    fn aes_gcm_envelope_roundtrip_and_security_properties() {
        let key = aes_gcm_envelope::generate_key().expect("应生成 32 字节随机密钥");
        let other_key = aes_gcm_envelope::generate_key().expect("应生成另一把随机密钥");
        assert_ne!(key, other_key, "两次生成的随机密钥不应相同");

        let plaintext = b"sk-mori-secret-utf8-\xe6\xa3\xae\xe5\xb1\xbf";
        let sealed1 = aes_gcm_envelope::seal(&key, plaintext).expect("首次加密应成功");
        let sealed2 = aes_gcm_envelope::seal(&key, plaintext).expect("二次加密应成功");

        // 随机 nonce 唯一性:相同明文两次封装产生不同 nonce 与密文
        assert_ne!(&sealed1[..12], &sealed2[..12], "每次加密必须使用独立随机 nonce");
        assert_ne!(sealed1, sealed2, "相同明文不应产生相同密文");

        // 正确密钥往返还原
        assert_eq!(aes_gcm_envelope::open(&key, &sealed1).unwrap(), plaintext);
        assert_eq!(aes_gcm_envelope::open(&key, &sealed2).unwrap(), plaintext);

        // 篡改 nonce / 密文 / GCM tag 均必须拒绝
        let mut tampered_nonce = sealed1.clone();
        tampered_nonce[0] ^= 0x01;
        assert!(aes_gcm_envelope::open(&key, &tampered_nonce).is_err());

        let mut tampered_cipher = sealed1.clone();
        tampered_cipher[12] ^= 0x80;
        assert!(aes_gcm_envelope::open(&key, &tampered_cipher).is_err());

        let mut tampered_tag = sealed1.clone();
        let last = tampered_tag.len() - 1;
        tampered_tag[last] ^= 0x01;
        assert!(aes_gcm_envelope::open(&key, &tampered_tag).is_err());

        // 错误密钥拒绝解密
        assert!(aes_gcm_envelope::open(&other_key, &sealed1).is_err());

        // 截断输入拒绝(小于 12B nonce + 16B tag = 28B)
        for bad_len in [0usize, 1, 11, 12, 16, 27] {
            assert!(
                aes_gcm_envelope::open(&key, &vec![0u8; bad_len]).is_err(),
                "长度 {bad_len} 的截断载荷必须被拒绝"
            );
        }
    }

    /// 空串保持空串(未配置语义,is_empty 判断不被破坏)
    #[test]
    fn empty_stays_empty() {
        assert_eq!(protect("").unwrap(), "");
        assert_eq!(unprotect(""), "");
    }

    /// 非 Windows/非 Unix 目标默认拒绝新增明文凭据持久化。
    #[cfg(not(any(windows, unix)))]
    #[test]
    fn unsupported_platform_rejects_plaintext_by_default() {
        std::env::remove_var("KEDAI_ALLOW_INSECURE_PLAINTEXT_SECRETS");
        let error = protect("sk-test").expect_err("默认必须拒绝明文 API Key");
        assert!(error.contains("拒绝持久化明文 API Key"));
    }

    /// Android:enc:v1: 前缀语义与桌面一致(is_protected 判定不因平台分叉)
    #[test]
    fn enc_prefix_is_recognized_on_all_platforms() {
        assert!(is_protected("enc:v1:AAAA"));
        assert!(!is_protected("plain:v1:xxxx"));
        assert!(!is_protected("sk-legacy"));
    }

    /// 旧版无前缀明文可直接读取(向后兼容)
    #[test]
    fn legacy_plaintext_is_read_as_is() {
        assert_eq!(unprotect("sk-legacy-key"), "sk-legacy-key");
        assert!(!is_protected("sk-legacy-key"), "旧明文不应被判定为已加密");
    }

    /// 显式明文前缀可去壳(降级路径)
    #[test]
    fn plain_prefix_is_stripped() {
        assert_eq!(unprotect("plain:v1:sk-x"), "sk-x");
    }

    /// 损坏密文不返回垃圾内容,按未配置处理(避免把密文当 Key 发上游)
    #[test]
    fn corrupted_ciphertext_returns_empty() {
        assert_eq!(unprotect("enc:v1:!!!not-base64!!!"), "");
        assert_eq!(unprotect("enc:v1:AAAAAAAAAAA="), "");
    }
}
