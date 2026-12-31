use super::*;
use serde_json::json;

pub(super) fn manifest() -> Value {
    json!({"apiVersion":1,"id":"case.test","name":"样例","author":"样例","version":"1.0.0",
   "minHostVersion":"0.5.5","entry":"main.js","types":["utility"],"permissions":[],
   "settings":{},"assets":[]})
}
pub(super) fn files(manifest: &Value, main: &str) -> Value {
    json!([{"path":"manifest.json","text":manifest.to_string()},{"path":"main.js","text":main}])
}

#[test]
fn invalid_packages_never_run_during_inspection() {
    let base = manifest();
    for (field, v) in [
        ("id", json!("Mori.Sample")),
        ("id", json!("com.-x")),
        ("id", json!("com.a.")),
        ("version", json!("1.0.0-rc")),
        ("entry", json!("run.js")),
        ("types", json!([])),
        ("types", json!(["theme"])),
        ("types", json!(["panel"])),
        ("permissions", json!(["ui", "ui"])),
        ("permissions", json!(["platform"])),
        ("assets", json!(["assets/a.jpg"])),
        (
            "settings",
            json!({"x":{"type":"text","default":"a","label":"文字"}}),
        ),
        ("minHostVersion", json!("9.0.0")),
        ("apiVersion", json!(2)),
        ("extra", json!(true)),
    ] {
        let mut invalid = base.clone();
        invalid[field] = v;
        assert!(
            package::from_files(&files(&invalid, "while(true){}")).is_err(),
            "{field}"
        );
    }
    let mut duplicate = files(&base, "");
    duplicate[0]["text"] = json!(base.to_string().replacen('{', r#"{"apiVersion":1,"#, 1));
    assert!(package::from_files(&duplicate).is_err());
    let mut nested = files(&base, "");
    nested
        .as_array_mut()
        .unwrap()
        .push(json!({"path":"ui/state.json","text":"{\"values\":[1,2]}"}));
    assert!(package::from_files(&nested).is_ok());
    nested
        .as_array_mut()
        .unwrap()
        .push(json!({"path":"ui/STATE.json","text":"{}"}));
    assert!(package::from_files(&nested).is_err());
}
#[test]
fn reject_unsafe_or_ambiguous_container_shapes() {
    let pkg = package::from_files(&files(&manifest(), "")).unwrap();
    let data = pkg.archive().unwrap();
    let cd = data.windows(4).position(|m| m == b"PK\x01\x02").unwrap();
    assert!(package::from_zip(&data).is_ok());
    for changed in [
        0,
        6,
        8,
        14,
        18,
        22,
        30,
        cd + 8,
        cd + 10,
        cd + 16,
        cd + 20,
        cd + 24,
        cd + 42,
        cd + 46,
        data.len() - 7,
    ] {
        let mut altered = data.clone();
        altered[changed] ^= 1;
        assert!(package::from_zip(&altered).is_err(), "offset {changed}");
    }
    let mut link = data.clone();
    link[cd + 5] = 3;
    link[cd + 40..cd + 42].copy_from_slice(&0xa1ffu16.to_le_bytes());
    assert!(package::from_zip(&link).is_err());
    let mut appended = data;
    appended.push(0);
    assert!(package::from_zip(&appended).is_err());
}
#[test]
fn canonical_json_forbids_ambiguous_keys_or_unbounded_nested_objects() {
    assert!(parse_unique(r#"{"ok":{"a":1,"a":2}}"#.as_bytes()).is_err());
    assert!(parse_unique(r#"{"key":1,"k\u0065y":2}"#.as_bytes()).is_err());
    assert!(parse_unique(b"[true] false").is_err());
    assert!(parse_unique(r#"{"allowed":[1,"值",null,true]}"#.as_bytes()).is_ok());
}

fn empty_reply() -> Value {
    json!({"actions":[],"view":{"panels":[],"buttons":[],"shortcuts":[]},"subscriptions":[],"storage":{},"logs":[]})
}
#[test]
fn host_rechecks_every_output_even_when_bridge_mistakenly_allows_it() {
    let mut mf = manifest();
    let mut r = empty_reply();
    assert!(policy::reply(&mf, "start", &r).is_ok());
    for (key, value) in [
        ("logs", json!([{"level":"info","text":"ok"}])),
        ("storage", json!({"s.test":true})),
        ("subscriptions", json!(["message"])),
        ("actions", json!([{"type":"ui.toast","text":"ok"}])),
        ("actions", json!([{"type":"plugin.uninstall"}])),
        ("actions", json!([{"type":"memory.add","text":"ok"}])),
        (
            "actions",
            json!([{"type":"model.generate","prompt":"ok","maxTokens":15}]),
        ),
    ] {
        let mut reply = r.clone();
        reply[key] = value;
        assert!(policy::reply(&mf, "action", &reply).is_err(), "{key}");
    }
    mf["permissions"] = json!(["ui", "storage", "events", "debug", "model"]);
    r["actions"] = json!([{"type":"model.generate","prompt":"合成","maxTokens":512}]);
    assert!(policy::reply(&mf, "start", &r).is_err());
    assert!(policy::reply(&mf, "action", &r).is_ok());
    r["actions"][0]["maxTokens"] = json!(4097);
    assert!(policy::reply(&mf, "action", &r).is_err());
    r["actions"] = json!([{"type":"plugin.uninstall"},{"type":"plugin.uninstall"}]);
    assert!(policy::reply(&mf, "action", &r).is_err());
    r["actions"] = json!([]);
    r["view"]["panels"] =
        json!([{"id":"entry","title":"图","text":"","image":"https://example.invalid/a.png"}]);
    assert!(policy::reply(&mf, "action", &r).is_err());
    r["view"]["panels"] = json!([]);
    r["storage"] = json!({"s.entry":{"constructor":false}});
    assert!(policy::reply(&mf, "action", &r).is_err());
    r["storage"] = json!({});
    r["subscriptions"] = json!(["action"]);
    assert!(policy::reply(&mf, "action", &r).is_err());
}
#[test]
fn data_redacted_before_vm_and_events_cannot_smuggle_other_domains() {
    let mf = manifest();
    let input = json!({"appearance":{"mobile":false,"theme":"wood","dark":false},
    "session":{"id":"s","title":"private"},"messages":[{"id":123,"content":"private","role":"user"}],
    "character":{"id":"a","name":"private","description":"private","firstMes":"private"},
    "entries":[{"id":"x","title":"private","content":"private"}],"memories":[{"id":"m","content":"private"}],
    "variables":{"example":"private"}});
    let filtered = policy::context(&mf, &input).unwrap();
    assert_eq!(filtered, json!({"appearance":input["appearance"]}));
    for event in [
        json!({"type":"message"}),
        json!({"type":"modelResult","text":"hidden"}),
        json!({"type":"mediaResult"}),
        json!({"type":"start","media":{"name":"x"}}),
        json!({"type":"action","id":"__proto__"}),
    ] {
        assert!(policy::event(&mf, &event).is_err());
    }
}

#[test]
fn previews_still_validate_unauthorized_input_shapes() {
    let pkg = package::from_files(&files(&manifest(), "")).unwrap();
    let req = json!({"event":{"type":"start"},"context":{"appearance":{"mobile":true,"dark":false,"theme":"paper"}}});
    assert!(runtime::prepare(&pkg, &req, &json!([]), &json!({}), true).is_err());
    assert!(runtime::prepare(&pkg, &req, &json!({}), &json!(false), true).is_err());
}

#[test]
fn unpacked_packages_reject_name_aliases_and_resource_collisions() {
    let grain = include_bytes!("../../../examples/mori/paper/assets/grain.png");
    let mut mf = manifest();
    mf["assets"] = json!(["assets/paper.png", "assets/Paper.png/nested.png"]);
    let mut invalid = files(&mf, "");
    for path in mf["assets"].as_array().unwrap() {
        invalid
            .as_array_mut()
            .unwrap()
            .push(json!({"path":path,"base64":encode(grain)}));
    }
    assert!(package::from_files(&invalid).is_err());
}

#[test]
fn media_types_validate_full_headers_and_declared_sizes() {
    let png = include_bytes!("../../../examples/mori/paper/assets/grain.png");
    assert!(media::verify("a.png", png).is_ok());
    assert!(media::verify("a.jpg", png).is_err());
    assert!(media::verify("a.webp", b"RIFF\x04\0\0\0WEBP").is_err());
    assert!(media::verify("a.mp3", b"ID3\x03\0\0\0\0\0\0").is_err());
    assert!(media::verify("a.wav", b"RIFF\x04\0\0\0WAVE").is_err());
    let mut frame = vec![0; 417];
    frame[..4].copy_from_slice(&[255, 251, 144, 0]);
    assert!(media::verify("clip.mp3", &frame).is_ok());
    let mut tag = b"ID3\x04\0\0\0\0\0\0".to_vec();
    tag.extend_from_slice(&frame);
    assert!(media::verify("clip.mp3", &tag).is_ok());
    assert!(media::verify("clip.mp3", &tag[..tag.len() - 1]).is_err());
    let riff=b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x02\0\0\0\0\0";
    assert!(media::verify("clip.wav", riff).is_ok());
    assert!(media::user_media(
        &json!({"name":"clip.wav","mime":"audio/wav","base64":encode(riff)})
    )
    .is_ok());
    assert!(media::user_media(
        &json!({"name":"./clip.wav","mime":"audio/wav","base64":encode(riff)})
    )
    .is_err());
    assert!(media::user_media(
        &json!({"name":"clip.wav","mime":"audio/mpeg","base64":encode(riff)})
    )
    .is_err());
    assert_eq!(
        decode(&json!(encode(&[1; 32])), 31).unwrap_err().status,
        StatusCode::PAYLOAD_TOO_LARGE
    );
}

#[test]
fn schema_migration_drops_removed_incompatible_or_out_of_range_values() {
    let mut mf = manifest();
    mf["permissions"] = json!(["settings"]);
    mf["settings"] = json!({
        "active":{"type":"boolean","label":"显示","default":true},
        "count":{"type":"number","min":1,"max":5,"label":"次数","default":3},
        "choice":{"type":"select","options":["red","blue"],"label":"样式","default":"blue"},
        "title":{"type":"text","label":"标题","default":"新"}
    });
    manifest::verify(&mf).unwrap();
    let mut old = json!({"manifest":mf,"settings":{"active":false,"count":7,"choice":"green","title":"旧","extra":true}});
    old["manifest"]["settings"]["title"]["type"] = json!("select");
    let migrated = manifest::migrate(&mf, &old).unwrap();
    assert_eq!(
        migrated,
        json!({"active":false,"count":3,"choice":"blue","title":"新"})
    );
    manifest::check_settings(&mf, &migrated).unwrap();
    let mut invalid = migrated;
    invalid["active"] = json!("false");
    assert!(manifest::check_settings(&mf, &invalid).is_err());
    mf["settings"]["choice"]["options"] = json!(["blue", "blue"]);
    assert!(manifest::verify(&mf).is_err());
}

#[test]
fn advertised_limits_are_checked_before_unbounded_allocation() {
    let mut files = files(&manifest(), "");
    files[1]["text"] = json!("a".repeat(256 * KIB + 1));
    assert_eq!(
        package::from_files(&files).unwrap_err().status,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    files[1]["text"] = json!("");
    files[0]["text"] = json!("x".repeat(24 * KIB + 1));
    assert_eq!(
        package::from_files(&files).unwrap_err().status,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let mut storage = json!({});
    for i in 0..129 {
        storage[format!("s.key{i}")] = json!(true);
    }
    assert!(policy::storage(&storage).is_err());
    assert!(policy::storage(&json!({"s.deep":"x".repeat(64*KIB)})).is_err());
    let mut huge = empty_reply();
    huge["actions"] = json!(vec![json!({"type":"ui.toast","text":"ok"}); 9]);
    let mut mf = manifest();
    mf["permissions"] = json!(["ui"]);
    assert!(policy::reply(&mf, "start", &huge).is_err());
    assert!(package::limit("assets/中文 文件夹/浮光.jpg").is_ok());
    for path in [
        "/assets/a.jpg",
        "assets/../x.png",
        "assets/CON.jpg",
        "assets/AUX .wav",
        "assets/test.PNG",
        "locales/nested/de.json",
        "assets/dir\\name.wav",
        "assets/\0x.jpg",
    ] {
        assert!(package::limit(path).is_err());
    }
}

#[test]
fn syntax_failure_identifies_the_main_line_without_exposing_code() {
    let err = runtime::check_syntax("const x=1;\nconst y=2;\nlet private_field=;").unwrap_err();
    assert!(!err.message.contains("private_field"));
    assert!(err.message.contains("第 3 行"), "{}", err.message);
}
#[test]
fn deflate_and_descriptor_import_validate_offsets_crc_and_size() {
    use flate2::{write::DeflateEncoder, Compression};
    use std::io::Write;
    let original = package::from_files(&files(&manifest(), "mori.ui.toast('合成');\n")).unwrap();
    let archive = original.archive().unwrap();
    let cd = archive.windows(4).position(|m| m == b"PK\x01\x02").unwrap();
    let local2 = archive
        .windows(4)
        .position(|m| m == b"PK\x03\x04" && m.as_ptr() != archive.as_ptr())
        .unwrap();
    let cd2 = archive
        .windows(4)
        .enumerate()
        .position(|(i, m)| i > cd && m == b"PK\x01\x02")
        .unwrap();
    let start = 30 + u16::from_le_bytes([archive[26], archive[27]]) as usize;
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&archive[start..local2]).unwrap();
    let payload = encoder.finish().unwrap();
    for descriptor in [false, true] {
        let mut altered = archive[..start].to_vec();
        altered[8] = 8;
        altered[18..22].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        altered.extend_from_slice(&payload);
        if descriptor {
            altered[6] |= 8;
            let body = altered[14..26].to_vec();
            altered[14..26].fill(0);
            altered.extend_from_slice(b"PK\x07\x08");
            altered.extend_from_slice(&body);
        }
        let new_offset = altered.len();
        altered.extend_from_slice(&archive[local2..]);
        let new_cd = cd - local2 + new_offset;
        let new_cd2 = cd2 - local2 + new_offset;
        if descriptor {
            altered[new_cd + 8] |= 8;
        }
        altered[new_cd + 10] = 8;
        altered[new_cd + 20..new_cd + 24].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        altered[new_cd2 + 42..new_cd2 + 46].copy_from_slice(&(new_offset as u32).to_le_bytes());
        let len = altered.len();
        altered[len - 6..len - 2].copy_from_slice(&(new_cd as u32).to_le_bytes());
        assert_eq!(package::from_zip(&altered).unwrap().digest, original.digest);
        altered[start] ^= 0x20;
        assert!(package::from_zip(&altered).is_err());
    }
}

#[test]
fn storage_uses_javascript_safe_integer_semantics_for_all_number_formats() {
    for number in [json!(9_007_199_254_740_991_i64), json!(-0.5), json!(1e-12)] {
        assert!(policy::storage(&json!({"v.score":number})).is_ok());
    }
    for number in [json!(1e+21), json!(-1e+21), json!(9_007_199_254_740_992.0)] {
        assert!(policy::storage(&json!({"v.score":number})).is_err());
    }
}
