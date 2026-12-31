// 只在编译阶段读取 dist。内容指纹仍按原始路径和原始字节计算，与压缩级别无关。
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    println!("cargo:rerun-if-changed=../../web/dist");
    println!("cargo:rerun-if-changed=build.rs");
    let dist = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("../../web/dist");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut files = Vec::new();
    collect_files(&dist, &dist, &mut files);
    files.sort();

    let mut hash = 0xcbf29ce484222325u64;
    let mut mix = |bytes: &[u8]| {
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    };
    let mut entries = Vec::with_capacity(files.len());
    for (idx, rel) in files.iter().enumerate() {
        let key = rel.to_str().expect("资源路径需为 UTF-8").replace('\\', "/");
        let raw = fs::read(dist.join(rel)).expect("无法读取前端资源");
        mix(key.as_bytes());
        mix(&[0]);
        mix(&raw);
        mix(&[0xff]);

        let stored = mori_embed::pack(&raw);
        let file = format!("asset-{idx}.bin");
        fs::write(out.join(&file), stored).expect("无法写入前端资源");
        entries.push((key, raw.len(), file));
    }
    // Path 的分段排序与 URL 的逐字节比较可能不同。查询表单独排序，保留原指纹顺序。
    entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let mut index = String::from("&[\n");
    for (key, size, file) in entries {
        writeln!(
            index,
            "Asset {{ key: {key:?}, size: {size}, data: include_bytes!({file:?}) }},"
        )
        .unwrap();
    }
    index.push_str("]\n");
    fs::write(out.join("web_index.rs"), index).expect("无法生成前端资源索引");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    println!("cargo:rustc-env=KEDAI_DIST_HASH={hash:016x}");
    println!("cargo:rustc-env=KEDAI_BUILD_TIME={now}");
}

fn collect_files(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("请先构建 web/dist") {
        let entry = entry.expect("无法枚举前端资源");
        let path = entry.path();
        let kind = entry.file_type().expect("无法读取前端资源类型");
        if kind.is_dir() {
            collect_files(base, &path, out);
        } else if kind.is_file() {
            out.push(path.strip_prefix(base).unwrap().to_owned());
        } else {
            panic!("web/dist 只应包含常规文件和目录");
        }
    }
}
