// 先写入资料库标识再加载任何资源。桌面和手机在同一路径还原后都必须隔离原授权。
// 已有库没有恢复标记时继续沿用原键。损坏标记不能被当成原库。
pub(super) fn library_index(data_dir: &std::path::Path, html: Vec<u8>) -> Option<Vec<u8>> {
    let marker = data_dir.join(crate::config::LIBRARY_SCOPE_FILE);
    let id = match marker.symlink_metadata() {
        Ok(meta) if meta.is_file() && meta.len() == 36 => std::fs::read_to_string(marker).ok()?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            #[cfg(any(target_os = "android", test))]
            {
                let parent = data_dir.parent()?;
                if parent.parent().and_then(|p| p.file_name()) != Some("libraries".as_ref()) {
                    return Some(html);
                }
                parent.file_name()?.to_str()?.to_owned()
            }
            #[cfg(not(any(target_os = "android", test)))]
            return Some(html);
        }
        _ => return None,
    };
    if uuid::Uuid::parse_str(&id).ok()?.to_string() != id {
        return None;
    }
    let meta = format!(r#"<meta name="mori-library-id" content="{id}">"#);
    inject_meta(html, &meta)
}

fn inject_meta(mut html: Vec<u8>, meta: &str) -> Option<Vec<u8>> {
    // Vite 及历史补丁可能省略 html/head 起始标签。meta 会让浏览器建立隐式 head。
    // 仅消费文档开头的 BOM、空白、注释、文档类型和两个起始标签。
    static START: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let prefix = START.get_or_init(|| {
        regex::Regex::new(
            r#"(?is)\A\u{feff}?\s*(?:(?:<!--.*?-->|<!doctype\s+html(?:\s[^>]*)?>|<(?:html|head)(?:\s(?:[^"'>]|"[^"]*"|'[^']*')*)?>)\s*)*"#,
        ).expect("首页开头匹配规则")
    });
    let at = prefix.find(std::str::from_utf8(&html).ok()?)?.end();
    html.splice(at..at, meta.bytes());
    Some(html)
}

// Linux's original local edition contains only per-library illustration mappings.
// Keep the active HTML (including a compatible installed patch) entirely separate.
#[cfg(target_os = "linux")]
pub(super) fn with_illustrations(
    root: Option<&std::path::Path>,
    data_dir: &std::path::Path,
    html: Vec<u8>,
) -> Vec<u8> {
    #[derive(serde::Serialize, serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Artwork {
        places: std::collections::BTreeMap<String, String>,
        portraits: std::collections::BTreeMap<String, String>,
    }
    fn metadata(path: &std::path::Path) -> Option<String> {
        let file = path.join("mori-edition.json");
        let info = file.symlink_metadata().ok()?;
        if !info.is_file() || info.len() > 131072 {
            return None;
        }
        let art: Artwork = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
        if !art.portraits.values().all(|name| {
            matches!(
                name.strip_prefix('/').unwrap_or(name),
                "traveler0.png" | "traveler1.png" | "traveler2.png"
            )
        }) {
            return None;
        }
        let content = serde_json::to_string(&art)
            .ok()?
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;");
        Some(format!(r#"<meta name="mori-edition" content="{content}">"#))
    }
    let Some(root) = root else {
        return html;
    };
    if data_dir
        .join(crate::config::LIBRARY_SCOPE_FILE)
        .try_exists()
        .unwrap_or(true)
    {
        return html;
    }
    let Some(meta) = metadata(root) else {
        return html;
    };
    // A damaged optional mapping may never break a normal application launch.
    inject_meta(html.clone(), &meta).unwrap_or(html)
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    #[test]
    fn optional_illustrations_preserve_the_active_page_and_stay_in_the_old_library() {
        let dir = crate::utils::test_support::TempDataDir::new("illustrations");
        let entry = b"<!doctype html><html><head><title>active</title>".to_vec();
        let page = || super::with_illustrations(Some(dir.path()), dir.path(), entry.clone());
        assert_eq!(page(), entry);
        let json = dir.join("mori-edition.json");
        for invalid in [
            r#"{"places": {}, "portraits": {"x":"//traveler0.png"}}"#,
            r#"{"places": {}, "portraits": {"x":"https://invalid.example/portrait"}}"#,
            r#"{"places": {}, "portraits": {}, "script": "stale"}"#,
            "broken",
        ] {
            std::fs::write(&json, invalid).unwrap();
            assert_eq!(page(), entry);
        }
        std::fs::write(
            &json,
            r#"{"places": {"x":"<&><script>"},"portraits":{"p":"/traveler2.png"}}"#,
        )
        .unwrap();
        let html = String::from_utf8(page()).unwrap();
        assert!(html.contains("mori-edition") && html.contains("traveler2.png"));
        assert!(html.contains("<title>active</title>") && !html.contains("<script>"));
        assert!(html.contains("&lt;&amp;&gt;"));
        std::fs::write(dir.join(crate::config::LIBRARY_SCOPE_FILE), "restored").unwrap();
        assert_eq!(page(), entry);
    }

    use super::library_index;
    use std::path::Path;

    #[test]
    fn restored_index_uses_local_identity_even_at_the_original_path() {
        let temp = crate::utils::test_support::TempDataDir::new("restore-scope");
        let id = "2081828a-be17-43e9-8806-c9ef2037c889";
        let data = temp.join("data");
        std::fs::create_dir(&data).unwrap();
        let path = data.join(".mori-library-id");
        let source = b"<html><head><script>0</script>".to_vec();
        assert_eq!(library_index(&data, source.clone()).unwrap(), source);
        std::fs::write(&path, id).unwrap();
        let index = library_index(&data, source.clone()).unwrap();
        assert_eq!(
            String::from_utf8(index).unwrap(),
            format!(
                r#"<html><head><meta name="mori-library-id" content="{id}"><script>0</script>"#
            )
        );
        for invalid in ["", "not-a-library", "2081828a-be17-43e9-8806-c9ef2037c889Z"] {
            std::fs::write(&path, invalid).unwrap();
            assert!(library_index(&data, source.clone()).is_none());
        }
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert!(library_index(&data, source).is_none());
    }

    #[test]
    fn android_index_scopes_drafts_before_preload_without_paths() {
        let primary = Path::new("/private/app/data");
        let id = "24ac0500-808a-41ab-b482-09680aca0000";
        let alternate = Path::new("/private/app/libraries").join(id).join("data");
        let meta = format!(r#"<meta name="mori-library-id" content="{id}">"#);
        for prefix in [
            "<!doctype html><html><head>",
            "<!DOCTYPE html>\n<!-- head --><HTML lang='zh'><HEAD id='entry'>",
            "<!DOCTYPE html><html lang=\"zh\">",
            "<!doctype html>",
            "",
        ] {
            let assets =
                r#"<link rel="modulepreload" href="/boot.js"><script type="module"></script>"#;
            let source = format!("{prefix}{assets}").into_bytes();
            let scoped = library_index(&alternate, source.clone()).unwrap();
            assert_eq!(scoped, format!("{prefix}{meta}{assets}").as_bytes());
            assert_eq!(library_index(primary, source.clone()).unwrap(), source);
        }
        let invalid = Path::new("/private/app/libraries/not-an-id/data");
        assert!(library_index(invalid, b"<head>".to_vec()).is_none());
    }
}
