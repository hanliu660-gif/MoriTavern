// 内嵌索引由构建脚本按 URL 排序。只展开当前请求的文件，避免一次性解包整个前端。

struct Asset {
    key: &'static str,
    size: usize,
    data: &'static [u8],
}
static WEB_DIST: &[Asset] = include!(concat!(env!("OUT_DIR"), "/web_index.rs"));

impl Asset {
    fn read(&self) -> Option<Vec<u8>> {
        mori_embed::unpack(self.data, self.size)
    }
}

/// 读取单个前端资源。调试版保留磁盘覆盖，发布版本无需外置目录。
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

    // 与原来按 Path 查找时一致，允许 URL 中连续的分隔符。
    let normalized;
    let key = if key.contains("//") || key.ends_with('/') {
        normalized = key
            .split('/')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("/");
        normalized.as_str()
    } else {
        key
    };
    let idx = WEB_DIST.binary_search_by(|file| file.key.cmp(key)).ok()?;
    WEB_DIST[idx].read()
}

/// 返回首个内嵌的 assets 路径，供静态路由校验缓存策略。
pub fn first_asset_path() -> Option<String> {
    WEB_DIST
        .iter()
        .find(|a| a.key.starts_with("assets/"))
        .map(|a| a.key.to_owned())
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
        let dir = std::env::temp_dir().join(format!("mori-assets-test-{stamp}"));
        std::fs::create_dir_all(&dir).unwrap();

        std::fs::write(dir.join("a.txt"), b"hello").unwrap();
        let h1 = fnv_hash_dir_check(&dir);
        assert_eq!(h1, fnv_hash_dir_check(&dir));
        std::fs::write(dir.join("a.txt"), b"hello!").unwrap();
        let h2 = fnv_hash_dir_check(&dir);
        assert_ne!(h1, h2);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn embedded_files_roundtrip_and_keep_original_fingerprint() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/dist");
        assert_eq!(
            super::dist_hash(),
            format!("{:016x}", fnv_hash_dir_check(&dir))
        );
        let files = super::WEB_DIST;
        assert!(files.windows(2).all(|pair| pair[0].key < pair[1].key));
        for file in files {
            let raw = std::fs::read(dir.join(file.key)).unwrap();
            assert!(file.data.len() <= raw.len());
            assert_eq!(file.read().as_deref(), Some(raw.as_slice()), "{}", file.key);
        }
        assert_eq!(super::get_file("/"), super::get_file("index.html"));
        assert_eq!(super::get_file("missing/no-such-file"), None);
        if let Some(p) = super::first_asset_path() {
            assert!(super::get_file(&p).is_some());
            assert_eq!(super::get_file(&p), super::get_file(&p.replace('/', "//")));
        }
    }

    #[test]
    fn corrupt_or_truncated_asset_is_never_served() {
        let invalid = super::Asset {
            key: "broken",
            size: 42,
            data: b"not zlib",
        };
        assert!(invalid.read().is_none());
        if let Some(file) = super::WEB_DIST
            .iter()
            .find(|entry| entry.size > entry.data.len())
        {
            let short = super::Asset {
                key: "short",
                size: file.size,
                data: &file.data[..file.data.len() - 1],
            };
            assert!(short.read().is_none());
            let wrong = super::Asset {
                key: "mismatch",
                size: file.size + 1,
                data: file.data,
            };
            assert!(wrong.read().is_none());
        }
    }
}
