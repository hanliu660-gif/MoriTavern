//! 离线词表按需加载。保持上游 CoreBPE 的分词、特殊符号和编码编号不变。
pub use tiktoken_rs::CoreBPE;
use tiktoken_rs::Rank;

struct Vocab {
    slots: usize,
    size: usize,
    special: &'static [(&'static str, Rank)],
    data: &'static [u8],
}
include!(concat!(env!("OUT_DIR"), "/vocab.rs"));

// 词元切分规范与 tiktoken-rs 0.12 的 openai_public 一致。
// o200k 已公开常量。其余两套升级时须运行逐词元及多语种对照测试。
const P50K_PATTERN: &str =
    r"'(?:[sdmt]|ll|ve|re)| ?\p{L}++| ?\p{N}++| ?[^\s\p{L}\p{N}]++|\s++$|\s+(?!\S)|\s";
const CL100K_PATTERN: &str = r"'(?i:[sdmt]|ll|ve|re)|[^\r\n\p{L}\p{N}]?+\p{L}++|\p{N}{1,3}+| ?[^\s\p{L}\p{N}]++[\r\n]*+|\s++$|\s*[\r\n]|\s+(?!\S)|\s";

/// 只按需展开指定词表。失败返回 None，由上层按模型回退。
pub fn load(name: &str) -> Option<CoreBPE> {
    let (vocab, pattern) = match name {
        "p50k_base" => (&P50K, P50K_PATTERN),
        "cl100k_base" => (&CL100K, CL100K_PATTERN),
        "o200k_base" => (&O200K, tiktoken_rs::O200K_BASE_PAT_STR),
        _ => return None,
    };
    vocab.open(pattern)
}

impl Vocab {
    fn open(&self, pattern: &str) -> Option<CoreBPE> {
        let raw = mori_embed::unpack(self.data, self.size)?;
        if self.slots > raw.len() {
            return None;
        }
        let (lengths, mut pool) = raw.split_at(self.slots);
        if lengths.iter().map(|&n| usize::from(n)).sum::<usize>() != pool.len() {
            return None;
        }
        let encoder = lengths
            .iter()
            .enumerate()
            .filter_map(|(rank, &n)| {
                if n == 0 {
                    return None;
                }
                let (token, rest) = pool.split_at(usize::from(n));
                pool = rest;
                Some((token.to_vec(), rank as Rank))
            })
            .collect();
        drop(raw);
        let special = self
            .special
            .iter()
            .map(|&(s, rank)| (s.to_owned(), rank))
            .collect();
        CoreBPE::new(encoder, special, pattern).ok()
    }
}

#[cfg(test)]
mod tests;
