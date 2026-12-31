// 通过 tiktoken-rs 的公开接口取得原始字节，不读取开发机的 Cargo 缓存路径。
// 原始词表只用于构建与测试，应用只内嵌按编号排列的字节和一张长度表。
use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use tiktoken_rs::{CoreBPE, Rank};

fn pack(out: &Path, code: &mut String, name: &str, bpe: CoreBPE, slots: usize) {
    let mut special = Vec::new();
    for key in bpe.special_tokens() {
        let ids = bpe.encode_with_special_tokens(key);
        assert_eq!(ids.len(), 1, "特殊词元必须只有一个编号");
        special.push((key, ids[0]));
    }
    special.sort_unstable_by_key(|e| e.1);

    let mut raw = vec![0u8; slots];
    for index in 0..slots {
        let rank = index as Rank;
        if special.iter().any(|&(_, id)| id == rank) {
            continue; // p50k 的 50256 是特殊词元，保留编号空位。
        }
        let token = bpe.decode_bytes(&[rank]).expect("普通词元的编号不连续");
        assert!(!token.is_empty());
        raw[index] = u8::try_from(token.len()).expect("词元长度超出编码范围");
        raw.extend_from_slice(&token);
    }
    assert!(
        bpe.decode_bytes(&[slots as Rank]).is_err(),
        "分词库升级后请复核词表范围"
    );
    let file = format!("{name}.z");
    fs::write(out.join(&file), mori_embed::pack(&raw)).expect("写入压缩词表失败");
    writeln!(code,
        "static {name}: Vocab = Vocab {{ slots: {slots}, size: {}, special: &{special:?}, data: include_bytes!({file:?}) }};",
        raw.len()
    ).unwrap();
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let out = std::path::PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut code = String::new();
    pack(
        &out,
        &mut code,
        "P50K",
        tiktoken_rs::p50k_base().unwrap(),
        50281,
    );
    pack(
        &out,
        &mut code,
        "CL100K",
        tiktoken_rs::cl100k_base().unwrap(),
        100256,
    );
    pack(
        &out,
        &mut code,
        "O200K",
        tiktoken_rs::o200k_base().unwrap(),
        199998,
    );
    fs::write(out.join("vocab.rs"), code).expect("生成词表索引失败");
}
