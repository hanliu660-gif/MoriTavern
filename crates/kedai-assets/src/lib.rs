// Kedai 前端静态产物内嵌与构建指纹 crate。
// 生产发布版恒从编译期内嵌的 WEB_DIST 提供单文件零外置服务；
// 仅在 debug 构建且显式设置 KEDAI_WEB_DIR 时允许从磁盘直读，供前端开发期 0 秒 Rust 重编热迭代。
use include_dir::{include_dir, Dir};

static WEB_DIST: Dir<'static> = include_dir!("$CARGO_MANIFEST_DIR/../../web/dist");

/// 读取前端静态文件(如 "index.html" / "assets/index-xxx.js")。
pub fn get_file(rel: &str) -> Option<Vec<u8>> {
    let norm = rel.trim_start_matches('/');
    let key = if norm.is_empty() { "index.html" } else { norm };

    #[cfg(debug_assertions)]
    if let Ok(web_dir) = std::env::var("KEDAI_WEB_DIR") {
        if !key.contains("..") && !key.contains('\\') {
            let candidate = std::path::Path::new(&web_dir).join(key);
            if let Ok(bytes) = std::fs::read(candidate) {
                return Some(bytes);
            }
        }
    }

    WEB_DIST.get_file(key).map(|f| f.contents().to_vec())
}

/// 返回首个内嵌 `assets/*` 相对路径(供缓存策略单测对拍)。
pub fn first_asset_path() -> Option<String> {
    fn walk(dir: &Dir<'_>) -> Option<String> {
        for f in dir.files() {
            let p = f.path().to_string_lossy().replace('\\', "/");
            if p.starts_with("assets/") {
                return Some(p);
            }
        }
        for sub in dir.dirs() {
            if let Some(hit) = walk(sub) {
                return Some(hit);
            }
        }
        None
    }
    walk(&WEB_DIST)
}

/// 前端产物内容指纹(FNV-1a 64-bit hex)。
pub fn dist_hash() -> &'static str {
    env!("KEDAI_DIST_HASH")
}

/// 前端产物嵌入时间戳(UNIX 秒)。
pub fn build_time() -> &'static str {
    env!("KEDAI_BUILD_TIME")
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn fnv_hash_dir_check(dir: &Path) -> u64 {
        fn collect(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    collect(base, &path, out);
                } else if let Ok(rel) = path.strip_prefix(base) {
                    out.push(rel.to_path_buf());
                }
            }
        }
        let mut files = Vec::new();
        collect(dir, dir, &mut files);
        files.sort();
        let mut hash: u64 = 0xcbf29ce484222325;
        let mut mix = |bytes: &[u8]| {
            for b in bytes {
                hash ^= *b as u64;
                hash = hash.wrapping_mul(0x100000001b3);
            }
        };
        for rel in files {
            mix(rel.to_string_lossy().replace('\\', "/").as_bytes());
            mix(&[0]);
            if let Ok(content) = std::fs::read(dir.join(&rel)) {
                mix(&content);
            }
            mix(&[0xff]);
        }
        hash
    }

    #[test]
    fn dist_hash_and_build_time_are_non_empty() {
        assert_eq!(super::dist_hash().len(), 16);
        assert!(!super::build_time().is_empty());
    }

    #[test]
    fn hash_changes_with_content_and_is_deterministic() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("kedai-assets-test-{stamp}"));
        std::fs::create_dir_all(&dir).unwrap();

        std::fs::write(dir.join("a.txt"), b"hello").unwrap();
        let h1 = fnv_hash_dir_check(&dir);
        assert_eq!(h1, fnv_hash_dir_check(&dir));
        std::fs::write(dir.join("a.txt"), b"hello!").unwrap();
        let h2 = fnv_hash_dir_check(&dir);
        assert_ne!(h1, h2);

        std::fs::remove_dir_all(&dir).ok();
    }
}
