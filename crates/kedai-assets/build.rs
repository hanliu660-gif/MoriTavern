// 仅监听 web/dist 变更，计算 KEDAI_DIST_HASH 与 KEDAI_BUILD_TIME。
// 与 15.9 万行 kedai-server 彻底解耦：改前端只重编本 40 行 crate，改后端不再污染 rustc-env 缓存。
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    println!("cargo:rerun-if-changed=../../web/dist");
    println!("cargo:rerun-if-changed=build.rs");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let dist = manifest_dir.join("../../web/dist");
    let hash = fnv_hash_dir(&dist);
    println!("cargo:rustc-env=KEDAI_DIST_HASH={hash:016x}");

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    println!("cargo:rustc-env=KEDAI_BUILD_TIME={now}");
}

fn fnv_hash_dir(dir: &Path) -> u64 {
    let mut files: Vec<PathBuf> = Vec::new();
    collect_files(dir, dir, &mut files);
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
        if let Ok(content) = fs::read(dir.join(&rel)) {
            mix(&content);
        }
        mix(&[0xff]);
    }
    hash
}

fn collect_files(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(base, &path, out);
        } else if let Ok(rel) = path.strip_prefix(base) {
            out.push(rel.to_path_buf());
        }
    }
}
