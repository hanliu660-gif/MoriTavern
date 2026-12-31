use super::*;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};

pub(super) const ZIP_LIMIT: usize = 7 * MIB;
pub(super) const FILE_LIMIT: usize = 64;
pub(super) const TOTAL_LIMIT: usize = 6 * MIB;
pub(super) type Files = BTreeMap<String, Vec<u8>>;

#[derive(Debug)]
pub(super) struct Package {
    pub mf: Value,
    pub digest: String,
    files: Files,
}

impl Package {
    pub fn main(&self) -> Result<&str> {
        self.files
            .get("main.js")
            .and_then(|b| std::str::from_utf8(b).ok())
            .ok_or_else(|| bad("缺少有效的 main.js。"))
    }
    pub fn check_syntax(&self) -> Result<()> {
        runtime::check_syntax(self.main()?)
    }
    pub fn archive(&self) -> Result<Vec<u8>> {
        zip::pack(&self.files)
    }
    pub fn inspected(&self) -> Value {
        let files: Vec<Value> = self
            .files
            .iter()
            .map(|(path, bytes)| {
                if path.starts_with("assets/") {
                    json!({"path":path,"base64":encode(bytes)})
                } else {
                    json!({"path":path,"text":String::from_utf8_lossy(bytes)})
                }
            })
            .collect();
        json!({"manifest":self.mf,"digest":self.digest,"files":files})
    }
}
fn component(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_lowercase();
    let is_device = matches!(base.as_str(), "con" | "prn" | "aux" | "nul")
        || ["com", "lpt"].iter().any(|prefix| {
            base.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
    !name.is_empty()
        && !is_device
        && !name.starts_with([' ', '.'])
        && !name.ends_with([' ', '.'])
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '-' | '_'))
}
pub(super) fn limit(path: &str) -> Result<usize> {
    require(
        path.len() <= 120 && path.split('/').all(component),
        "包内路径无效，请检查长度、隐藏项和保留名。",
    )?;
    match path {
        "manifest.json" => Ok(24 * KIB),
        "main.js" | "README.md" => Ok(256 * KIB),
        _ if (path.starts_with("ui/") || path.starts_with("locales/"))
            && path.matches('/').count() == 1
            && path.ends_with(".json") =>
        {
            Ok(256 * KIB)
        }
        _ if path.starts_with("assets/")
            && matches!(
                path.rsplit('.').next(),
                Some("jpg" | "jpeg" | "png" | "webp" | "wav" | "mp3")
            ) =>
        {
            Ok(2 * MIB)
        }
        _ => Err(bad("不支持的文件或扩展名，请检查插件目录结构。")),
    }
}

pub(super) fn from_files(input: &Value) -> Result<Package> {
    let mut files = Files::new();
    let mut total = 0;
    for file in list(input, FILE_LIMIT)? {
        let path = label(&file["path"], 120)?;
        let bound = limit(path)?;
        let bytes = if path.starts_with("assets/") {
            fields(file, &["path", "base64"], &[])?;
            decode(&file["base64"], bound)?
        } else {
            fields(file, &["path", "text"], &[])?;
            let t = file["text"]
                .as_str()
                .ok_or_else(|| bad("文本文件必须提供 text。"))?;
            if t.len() > bound {
                return Err(quota(format!("{path} 超出单文件上限。")));
            }
            t.as_bytes().to_vec()
        };
        total += bytes.len();
        if total > TOTAL_LIMIT {
            return Err(quota("解包数据超过 6 MiB。"));
        }
        require(
            files.insert(path.to_owned(), bytes).is_none(),
            "插件包有重名文件。",
        )?;
    }
    validate(files)
}
pub(super) fn from_base64(data: &Value) -> Result<Package> {
    from_zip(&decode(data, ZIP_LIMIT)?)
}
pub(super) fn from_zip(data: &[u8]) -> Result<Package> {
    validate(zip::extract(data)?)
}

fn validate(files: Files) -> Result<Package> {
    let mut names = HashSet::new();
    let mut assets = HashSet::new();
    let mut hash = Sha256::new();
    let mut mf = None;
    require(files.contains_key("main.js"), "插件包缺少 main.js。")?;
    for (path, data) in &files {
        require(
            names.insert(path.to_lowercase()),
            "文件名在忽略大小写后重复。",
        )?;
        for part in [path.as_bytes(), data.as_slice()] {
            hash.update((part.len() as u64).to_be_bytes());
            hash.update(part);
        }
        if path.starts_with("assets/") {
            media::verify(path, data)?;
            assets.insert(path.as_str());
        } else {
            require(
                !data.contains(&0) && std::str::from_utf8(data).is_ok(),
                "文本文件必须是无空字节的 UTF-8。",
            )?;
            if path.ends_with(".json") {
                let value = parse_unique(data).map_err(|e| {
                    bad(format!(
                        "{path} 第 {} 行第 {} 列的 JSON 或字段名无效。",
                        e.line(),
                        e.column()
                    ))
                })?;
                if path == "manifest.json" {
                    mf = Some(value);
                }
            }
        }
    }
    for name in &names {
        require(
            name.match_indices('/')
                .all(|(i, _)| !names.contains(&name[..i])),
            "同一资源名称不能同时表示文件和目录。",
        )?;
    }
    let mf = mf.ok_or_else(|| bad("插件包缺少 manifest.json。"))?;
    manifest::verify(&mf).map_err(|err| bad(format!("manifest.json 校验失败，{}", err.message)))?;
    let declared = unique_strings(&mf["assets"], FILE_LIMIT)?;
    require(
        declared.len() == assets.len() && declared.iter().all(|p| assets.contains(p)),
        "manifest.json 的 assets 需与包内全部资源一致。",
    )?;
    Ok(Package {
        mf,
        files,
        digest: format!("{:x}", hash.finalize()),
    })
}
