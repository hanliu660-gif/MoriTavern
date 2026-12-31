use super::{load, CoreBPE};

fn verify(name: &str, original: CoreBPE, last: u32) {
    let loaded = load(name).expect("离线词表加载失败");
    assert_eq!(loaded.special_tokens(), original.special_tokens());
    // 逐编号对拍原始字节、特殊符号和空洞，包含不能单独解成 UTF-8 的词元。
    for id in 0..=last + 1 {
        assert_eq!(
            loaded.decode_bytes(&[id]).ok(),
            original.decode_bytes(&[id]).ok(),
            "{name} / {id}"
        );
    }
    let mut samples = vec![
        "",
        "森屿的树和海。",
        "a\r\nb\t🙂\u{200d}🌊",
        "I'm I'd YOU'VE he's we'll can't\n",
        "1 22 333 4444 1234567890",
        " \n \t\n  ",
        "e\u{301} /खेल/안녕 日本語，繁體！🇨🇳",
        "a///\n \t_Xyz99",
        "<|endoftext|> {{char}}",
        "  １２３４५۶۷  a.b...  / /\n",
        "function f(x) { return x ?? 42; }\n",
    ];
    samples.extend(original.special_tokens());
    for text in samples {
        assert_eq!(
            loaded.encode_ordinary(text),
            original.encode_ordinary(text),
            "{name}"
        );
        assert_eq!(
            loaded.encode_with_special_tokens(text),
            original.encode_with_special_tokens(text),
            "{name}"
        );
    }
    let corpus = (0..16384)
        .filter_map(|i| char::from_u32((i * 7919) % 0x110000))
        .collect::<String>();
    assert_eq!(
        loaded.encode_ordinary(&corpus),
        original.encode_ordinary(&corpus),
        "{name}"
    );
}

#[test]
fn p50k_parity() {
    verify("p50k_base", tiktoken_rs::p50k_base().unwrap(), 50280);
}
#[test]
fn cl100k_parity() {
    verify("cl100k_base", tiktoken_rs::cl100k_base().unwrap(), 100276);
}
#[test]
fn o200k_parity() {
    verify("o200k_base", tiktoken_rs::o200k_base().unwrap(), 200018);
}

#[test]
fn unknown_encoder_and_bad_table_return_none() {
    use super::{Vocab, P50K, P50K_PATTERN};

    assert!(load("unknown").is_none());
    for invalid in [
        Vocab {
            data: b"invalid",
            ..P50K
        },
        Vocab {
            data: &P50K.data[..P50K.data.len() - 1],
            ..P50K
        },
        Vocab {
            size: P50K.size + 1,
            ..P50K
        },
        Vocab {
            slots: P50K.size + 1,
            ..P50K
        },
        Vocab {
            slots: P50K.slots - 1,
            ..P50K
        },
    ] {
        assert!(invalid.open(P50K_PATTERN).is_none());
    }
}
