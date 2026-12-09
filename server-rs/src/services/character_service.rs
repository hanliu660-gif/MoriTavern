// 角色卡服务(与 Node 版 character.service.ts 对齐):上传/CRUD/文件落盘
use super::{log_query_failure, log_read_pool_failure};
use crate::models::db::{now_iso, Db};
use crate::models::types::CharacterRecord;
use crate::parsing::character_card::{parse_character_card, safe_file_name};
use crate::parsing::character_derived;
use rusqlite::{params, OptionalExtension};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use uuid::Uuid;

/// 内置「系统助手」角色 id(稳定,幂等;无提示词,作为默认助手使用)
pub const BUILTIN_SYSTEM_ID: &str = "builtin-system";

/// 角色行的 SELECT 列清单(两个调用点共用,**列序必须与 `row_to_character` 一致**:
/// 0 id / 1 name / 2 chara_name / 3 description / 4 file_path / 5 avatar_path /
/// 6 data_raw / 7 created_at / 8 derived_json)
const CHARACTER_COLUMNS: &str =
    "id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json";

/// 从 data_raw 提取备用开场列表(alternate_greetings):取非空字符串,空数组返回 None
///
/// 实现已迁至 `parsing::character_derived`(写入侧与回退路径共用的单一计算源),
/// 此处保留薄包装以免既有调用点与文档引用失效。
fn extract_alternate_greetings(data_raw: &Value) -> Option<Vec<String>> {
    character_derived::extract_alternate_greetings(data_raw)
}

pub struct CharacterService {
    db: Arc<Db>,
    data_dir: PathBuf,
}

/// 从一行 character 构造记录。
///
/// 派生字段来源(2026-09-17 P-11):优先读 `derived_json` 列(**零 JSON 解析**),
/// 该列为空/非法时**回退解析 `data_raw`**——列是缓存而非事实源,任何不确定都退回权威数据。
///
/// 列序约定(两个调用点的 SELECT 必须与之一致):
/// 0 id / 1 name / 2 chara_name / 3 description / 4 file_path / 5 avatar_path /
/// 6 data_raw / 7 created_at / 8 derived_json
fn row_to_character(row: &rusqlite::Row, with_data_raw: bool) -> rusqlite::Result<CharacterRecord> {
    let raw_str: Option<String> = row.get(6)?;
    let derived_str: Option<String> = row.get(8).unwrap_or_default();
    // 详情路径需要 data_raw 本体;列表路径不解析(除非派生列不可用而必须回退)
    let mut data_raw_value: Option<Value> = None;
    let derived: Option<Value> = derived_str
        .as_deref()
        .and_then(crate::parsing::character_derived::parse_derived_json);

    let record_fields = match derived {
        Some(d) => {
            if with_data_raw {
                data_raw_value = raw_str
                    .as_deref()
                    .and_then(|s| serde_json::from_str(s).ok());
            }
            DerivedFields {
                first_mes: character_derived::derived_str(&d, "first_mes"),
                alternate_greetings: character_derived::derived_string_list(
                    &d,
                    "alternate_greetings",
                ),
                regex_scripts: d
                    .get("regex_scripts")
                    .and_then(|v| serde_json::from_value(v.clone()).ok()),
                creator: character_derived::derived_str(&d, "creator"),
                character_version: character_derived::derived_str(&d, "character_version"),
                creator_notes: character_derived::derived_str(&d, "creator_notes"),
            }
        }
        None => {
            // 回退:解析 data_raw 现算(旧库未回填 / 旁路写入未同步时走这里)
            data_raw_value = raw_str
                .as_deref()
                .and_then(|s| serde_json::from_str::<Value>(s).ok());
            derive_from_data_raw(data_raw_value.as_ref())
        }
    };

    Ok(CharacterRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        chara_name: row.get(2)?,
        description: row.get(3)?,
        file_path: row.get(4)?,
        avatar_path: row.get(5)?,
        data_raw: if with_data_raw { data_raw_value } else { None },
        first_mes: record_fields.first_mes,
        alternate_greetings: record_fields.alternate_greetings,
        regex_scripts: record_fields.regex_scripts,
        card_plugins: None,
        creator: record_fields.creator,
        character_version: record_fields.character_version,
        creator_notes: record_fields.creator_notes,
        created_at: row.get(7)?,
    })
}

/// 派生字段集合(读取路径的内部中转,避免六个字段散着传)
struct DerivedFields {
    first_mes: Option<String>,
    alternate_greetings: Option<Vec<String>>,
    regex_scripts: Option<Vec<crate::parsing::regex_script::RegexScript>>,
    creator: Option<String>,
    character_version: Option<String>,
    creator_notes: Option<String>,
}

/// 回退路径:直接从 data_raw 现算派生字段(与 `compute_derived_json` 口径一致,
/// 后者是写入侧用的同一套规则;此处复用其输出再取字段,保证两条路径**不会漂移**)。
fn derive_from_data_raw(data_raw: Option<&Value>) -> DerivedFields {
    let Some(raw) = data_raw else {
        return DerivedFields {
            first_mes: None,
            alternate_greetings: None,
            regex_scripts: None,
            creator: None,
            character_version: None,
            creator_notes: None,
        };
    };
    let computed = character_derived::compute_derived_json(raw);
    let d: Value = serde_json::from_str(&computed).unwrap_or_else(|_| serde_json::json!({}));
    DerivedFields {
        first_mes: character_derived::derived_str(&d, "first_mes"),
        alternate_greetings: character_derived::derived_string_list(&d, "alternate_greetings"),
        regex_scripts: d
            .get("regex_scripts")
            .and_then(|v| serde_json::from_value(v.clone()).ok()),
        creator: character_derived::derived_str(&d, "creator"),
        character_version: character_derived::derived_str(&d, "character_version"),
        creator_notes: character_derived::derived_str(&d, "creator_notes"),
    }
}

impl CharacterService {
    pub fn new(db: Arc<Db>, data_dir: PathBuf) -> Self {
        std::fs::create_dir_all(data_dir.join("characters")).ok();
        std::fs::create_dir_all(data_dir.join("avatars")).ok();
        CharacterService { db, data_dir }
    }

    /// 列表不含 data_raw,按 created_at DESC。
    ///
    /// 2026-09-17 P-11:派生字段改读 `derived_json` 列(零 JSON 解析),故列表成本不再随
    /// 「卡数 × 卡体积」线性增长;列不可用时自动回退解析 data_raw(见 `row_to_character`)。
    /// `prepare_cached` 让语句在连接的语句缓存中复用(此前每次调用都重新 prepare)。
    pub fn list(&self) -> Vec<CharacterRecord> {
        let conn = match self.db.read() {
            Ok(c) => c,
            Err(e) => return log_read_pool_failure("角色列表", e),
        };
        let sql = format!("SELECT {CHARACTER_COLUMNS} FROM characters ORDER BY created_at DESC");
        let mut stmt = match conn.prepare_cached(&sql) {
            Ok(s) => s,
            Err(e) => return log_query_failure("角色列表 prepare", e),
        };
        let query = stmt.query_map([], |row| row_to_character(row, false));
        match query {
            Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
            Err(e) => log_query_failure("角色列表 query_map", e),
        }
    }

    pub fn get(&self, id: &str) -> Option<CharacterRecord> {
        let conn = self.db.read().ok()?;
        let sql = format!("SELECT {CHARACTER_COLUMNS} FROM characters WHERE id = ?1");
        conn.query_row(&sql, params![id], |row| row_to_character(row, true))
            .optional()
            .ok()
            .flatten()
    }

    /// 导出角色卡为双写 PNG(在 IEND 前同时写入 `chara` V2 与 `ccv3` V3 两个 tEXt 块)。
    /// 返回 `None` 表示角色不存在;若无 PNG 头像则自动用 1×1 透明 PNG 兜底。
    pub fn export_png(&self, id: &str) -> Option<Result<(String, Vec<u8>), String>> {
        let record = self.get(id)?;
        let raw = record.data_raw.unwrap_or_else(|| {
            serde_json::json!({
                "name": record.chara_name,
                "description": record.description,
            })
        });
        let avatar_bytes = record
            .avatar_path
            .as_deref()
            .and_then(|p| std::fs::read(p).ok());
        let file_stem = safe_file_name(if record.chara_name.is_empty() {
            &record.name
        } else {
            &record.chara_name
        });
        let file_name = if file_stem.is_empty() {
            format!("{id}.png")
        } else {
            format!("{file_stem}.png")
        };
        Some(
            crate::parsing::card_containers::embed_card_in_png(avatar_bytes.as_deref(), &raw)
                .map(|bytes| (file_name, bytes)),
        )
    }

    /// 启动时注入默认「系统助手」角色:无提示词(description/first_mes 为空),作为通用助手。
    /// 幂等:内置 id 已存在则跳过;删除后下次启动会重新补回(属默认角色)。
    pub fn seed_default_character(&self) {
        if self.get(BUILTIN_SYSTEM_ID).is_some() {
            // 幂等重刷存量 V3 卡:把 data 子对象中的空顶层字段补到顶层
            self.reflatten_v3_cards();
            return;
        }
        let data_raw = serde_json::json!({
            "spec": "chara_card_v2",
            "spec_version": "1.0",
            "name": "系统助手",
            "description": "",
            "first_mes": "",
        });
        let created_at = now_iso();
        let file_path = self.data_dir.join("characters").join("builtin-system.json");
        let _ = std::fs::write(
            &file_path,
            serde_json::to_vec_pretty(&data_raw).unwrap_or_default(),
        );
        let data_raw_str = serde_json::to_string(&data_raw).unwrap_or_else(|_| "{}".into());
        let derived = character_derived::compute_derived_json(&data_raw);
        let _ = self.db.write().execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                BUILTIN_SYSTEM_ID,
                "system",
                "系统助手",
                "",
                file_path.to_string_lossy().to_string(),
                Option::<String>::None,
                data_raw_str,
                created_at,
                derived
            ],
        );
    }

    /// 幂等迁移存量 V3 角色卡:V3 卡正文位于 data 子对象,旧版本导入时顶层 V2 字段为空,
    /// 导致人设(description/personality/scenario 等)未注入提示词。此处把空顶层字段
    /// 从 data 子对象补全并同步 description/chara_name 列。二次运行:顶层已补全 → 无变更。
    ///
    /// 2026-09-17 P-11:改为**单次全表扫描**(原实现先 `SELECT id` 再逐个 id 查 `data_raw`,
    /// 是 1+N 次查询的 N+1);同时同步 `derived_json` 列,避免补全后列表仍显示补全前的值。
    pub fn reflatten_v3_cards(&self) {
        use crate::parsing::character_card::flatten_v3_data;
        let conn = self.db.write();
        // 先读完 (id, data_raw),再统一处理:避免在遍历游标上执行 UPDATE
        let mut rows_data: Vec<(String, String)> = Vec::new();
        {
            let Ok(mut stmt) = conn.prepare("SELECT id, data_raw FROM characters") else {
                return;
            };
            let Ok(rows) = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            }) else {
                return;
            };
            for r in rows.flatten() {
                rows_data.push(r);
            }
        }
        for (id, raw_str) in rows_data {
            let Some(raw) = serde_json::from_str::<Value>(&raw_str).ok() else {
                continue;
            };
            // 非 V3 或已补全 → 无需写库
            let is_v3 = matches!(
                raw.get("spec").and_then(|s| s.as_str()),
                Some("chara_card_v3")
            );
            if !is_v3 {
                continue;
            }
            let fixed = flatten_v3_data(raw.clone());
            if fixed == raw {
                continue;
            }
            let new_raw_str = serde_json::to_string(&fixed).unwrap_or_else(|_| "{}".into());
            // description 列:补全后顶层优先(与 upload 行为一致)
            let description = fixed
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let chara_name = fixed
                .get("name")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .unwrap_or_default();
            // 派生列随 data_raw 同步重算(否则列表读到的是补全前的旧值)
            let derived = character_derived::compute_derived_json(&fixed);
            let _ = conn.execute(
                "UPDATE characters SET data_raw = ?1, description = ?2, chara_name = ?3, derived_json = ?4 WHERE id = ?5",
                params![new_raw_str, description, chara_name, derived, id],
            );
        }
    }

    pub fn upload(&self, buffer: &[u8], original_name: &str) -> Result<CharacterRecord, String> {
        let mut parsed = parse_character_card(buffer, original_name).map_err(|e| e.to_string())?;
        // 上传时自动规范化角色卡内嵌世界书(character_book.entries):
        // 修正关键词字段变体/逗号拆分、常态激发自动判定、属性默认自动,其余字段不动
        crate::parsing::world_book_convert::convert_world_book(&mut parsed.data);
        // 扩展名:优先原文件扩展名小写;无则按魔数推断
        let ext = detect_ext(original_name, buffer);
        let id = Uuid::new_v4().to_string();
        let safe = safe_file_name(original_name);
        let name = strip_ext(&safe);
        let file_name = format!("{id}{ext}");
        let chara_dir = self.data_dir.join("characters");
        let file_path = chara_dir.join(&file_name);
        let avatar_path = if let Some(avatar) = &parsed.avatar {
            let av_file = format!("{id}.png");
            let av_path = self.data_dir.join("avatars").join(&av_file);
            std::fs::write(&av_path, avatar).map_err(|e| format!("写头像失败: {e}"))?;
            Some(av_path.to_string_lossy().to_string())
        } else {
            None
        };
        std::fs::write(&file_path, buffer).map_err(|e| format!("写角色文件失败: {e}"))?;

        let chara_name = parsed
            .data
            .get("name")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| parsed.name.clone());
        let description = parsed
            .data
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let data_raw = serde_json::to_string(&parsed.data).unwrap_or_else(|_| "{}".into());
        let created_at = now_iso();

        let conn = self.db.write();
        let derived = character_derived::compute_derived_json(&parsed.data);
        conn.execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id,
                name,
                chara_name,
                description,
                file_path.to_string_lossy(),
                avatar_path.as_deref(),
                data_raw,
                created_at,
                derived
            ],
        )
        .map_err(|e| format!("写数据库失败: {e}"))?;

        let regex_scripts = crate::parsing::regex_script::extract_regex_scripts(&parsed.data);
        let regex_scripts = if regex_scripts.is_empty() {
            None
        } else {
            Some(regex_scripts)
        };
        let first_mes = parsed
            .data
            .get("first_mes")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let alternate_greetings = extract_alternate_greetings(&parsed.data);
        // 卡元数据三件套(远程资源页口令推导用)
        let pick_str = |key: &str| {
            parsed
                .data
                .get(key)
                .and_then(|v| v.as_str())
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.to_string())
        };
        let creator = pick_str("creator");
        let character_version = pick_str("character_version");
        let creator_notes = pick_str("creator_notes");
        Ok(CharacterRecord {
            id,
            name,
            chara_name,
            description,
            file_path: file_path.to_string_lossy().to_string(),
            avatar_path,
            data_raw: Some(parsed.data),
            first_mes,
            alternate_greetings,
            regex_scripts,
            card_plugins: None,
            creator,
            character_version,
            creator_notes,
            created_at,
        })
    }

    /// 直接创建一张干净的单人角色卡（供「从重型卡提取单人角色」落库，支持继承原卡头像）。
    pub fn create_clean_card(
        &self,
        card_json: &Value,
        source_avatar_path: Option<&str>,
    ) -> Result<CharacterRecord, String> {
        let id = uuid::Uuid::new_v4().to_string();
        let chara_name = card_json
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("提取角色")
            .to_string();
        let description = card_json
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let first_mes = card_json
            .get("first_mes")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        let creator_notes = card_json
            .get("creator_notes")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string);
        let safe_stem: String = chara_name
            .chars()
            .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
            .take(32)
            .collect();
        let file_name = format!(
            "{}_{}.json",
            if safe_stem.is_empty() {
                "extracted"
            } else {
                &safe_stem
            },
            &id[..8]
        );
        let file_path = self.data_dir.join("characters").join(&file_name);
        let json_str = serde_json::to_string_pretty(card_json).unwrap_or_else(|_| "{}".into());
        std::fs::write(&file_path, json_str.as_bytes())
            .map_err(|e| format!("写角色文件失败: {e}"))?;

        let avatar_path = source_avatar_path
            .filter(|p| !p.trim().is_empty() && std::path::Path::new(p).is_file())
            .and_then(|src| {
                let ext = std::path::Path::new(src)
                    .extension()
                    .and_then(|e| e.to_str())
                    .filter(|e| !e.is_empty())
                    .unwrap_or("png");
                let dst = self.data_dir.join("avatars").join(format!("{id}.{ext}"));
                std::fs::copy(src, &dst)
                    .ok()
                    .map(|_| dst.to_string_lossy().to_string())
            });

        let created_at = now_iso();
        let derived = character_derived::compute_derived_json(card_json);
        let conn = self.db.write();
        conn.execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id,
                chara_name,
                chara_name,
                description,
                file_path.to_string_lossy(),
                avatar_path.as_deref(),
                json_str,
                created_at,
                derived
            ],
        )
        .map_err(|e| format!("写数据库失败: {e}"))?;

        Ok(CharacterRecord {
            id,
            name: chara_name.clone(),
            chara_name,
            description,
            file_path: file_path.to_string_lossy().to_string(),
            avatar_path,
            data_raw: Some(card_json.clone()),
            first_mes,
            alternate_greetings: None,
            regex_scripts: None,
            card_plugins: None,
            creator: None,
            character_version: None,
            creator_notes,
            created_at,
        })
    }

    /// 更新 chara_name / description / first_mes / alternate_greetings,同步写回 data_raw,保留其余。
    ///
    /// 读改写收口:`SELECT(列+data_raw) → 内存改 → UPDATE` 全部在**同一写锁事务**内完成。
    /// 原实现先经只读池 `self.get()` 取快照、再另取写锁回写,两步间不持锁——并发更新同一张卡时,
    /// 后写者会用旧 data_raw 快照覆盖先写者写入的其它字段(世界书/脚本/契约),即丢更新。
    pub fn update(
        &self,
        id: &str,
        chara_name: Option<&str>,
        description: Option<&str>,
        first_mes: Option<&str>,
        alternate_greetings: Option<&[String]>,
    ) -> Option<CharacterRecord> {
        self.update_with_tags(
            id,
            chara_name,
            description,
            first_mes,
            alternate_greetings,
            None,
        )
    }

    /// 原子更新角色名称/设定/开场白/备用开场/标签，同步回写 data_raw（含 V3 data 子对象标签）。
    pub fn update_with_tags(
        &self,
        id: &str,
        chara_name: Option<&str>,
        description: Option<&str>,
        first_mes: Option<&str>,
        alternate_greetings: Option<&[String]>,
        tags: Option<&[String]>,
    ) -> Option<CharacterRecord> {
        // ===== 事务内:读旧值 → 合并 → 回写(含列更新) =====
        let (new_first_mes, new_alternate_greetings) = {
            let mut conn = self.db.write();
            let tx = conn.transaction().ok()?;
            let row: Option<(String, String, String)> = tx
                .query_row(
                    "SELECT chara_name, description, data_raw FROM characters WHERE id = ?1",
                    params![id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .ok()?;
            let (old_name, old_desc, old_raw) = row?;
            let mut data_raw: Value = serde_json::from_str(&old_raw)
                .unwrap_or_else(|_| Value::Object(Default::default()));
            if let Some(obj) = data_raw.as_object_mut() {
                if let Some(n) = chara_name {
                    obj.insert("name".into(), Value::String(n.to_string()));
                }
                if let Some(d) = description {
                    obj.insert("description".into(), Value::String(d.to_string()));
                }
                if let Some(f) = first_mes {
                    // 空串表示清空开场白
                    obj.insert("first_mes".into(), Value::String(f.to_string()));
                }
                if let Some(list) = alternate_greetings {
                    // 空数组表示清空备用开场
                    let arr: Vec<Value> = list
                        .iter()
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| Value::String(s.to_string()))
                        .collect();
                    if arr.is_empty() {
                        obj.remove("alternate_greetings");
                    } else {
                        obj.insert("alternate_greetings".into(), Value::Array(arr));
                    }
                }
                if let Some(raw_tags) = tags {
                    let mut clean_tags: Vec<Value> = Vec::new();
                    for t in raw_tags {
                        let s: String = t.trim().chars().take(24).collect();
                        if !s.is_empty()
                            && !clean_tags.iter().any(|v| v.as_str() == Some(s.as_str()))
                        {
                            clean_tags.push(Value::String(s));
                            if clean_tags.len() >= 20 {
                                break;
                            }
                        }
                    }
                    obj.insert("tags".into(), Value::Array(clean_tags.clone()));
                    if let Some(data_obj) = obj.get_mut("data").and_then(|v| v.as_object_mut()) {
                        data_obj.insert("tags".into(), Value::Array(clean_tags));
                    }
                }
            }
            let new_name = chara_name.unwrap_or(&old_name).to_string();
            let new_desc = description.unwrap_or(&old_desc).to_string();
            let data_raw_str = serde_json::to_string(&data_raw).unwrap_or_else(|_| "{}".into());
            // 派生列随 data_raw 同步重算(2026-09-17 P-11)
            let derived = character_derived::compute_derived_json(&data_raw);
            let n = tx
                .execute(
                    "UPDATE characters SET chara_name = ?1, description = ?2, data_raw = ?3, derived_json = ?4 WHERE id = ?5",
                    params![new_name, new_desc, data_raw_str, derived, id],
                )
                .ok()?;
            if n == 0 {
                return None;
            }
            tx.commit().ok()?;
            // 返回记录用的开场白/备用开场:有更新用新值,否则留给下方 self.get 从新 data_raw 提取
            let fm = match first_mes {
                Some(f) if !f.is_empty() => Some(f.to_string()),
                Some(_) => None,
                None => None,
            };
            let ag = match alternate_greetings {
                Some(list) => {
                    let v: Vec<String> = list
                        .iter()
                        .filter(|s| !s.trim().is_empty())
                        .cloned()
                        .collect();
                    if v.is_empty() {
                        None
                    } else {
                        Some(v)
                    }
                }
                None => None,
            };
            (fm, ag)
        };
        self.get(id).map(|mut c| {
            // get 返回的 first_mes 从新 data_raw 提取,已一致;仅兜底
            if let Some(f) = new_first_mes {
                if c.first_mes.is_none() {
                    c.first_mes = Some(f);
                }
            }
            if let Some(g) = new_alternate_greetings {
                if c.alternate_greetings.is_none() {
                    c.alternate_greetings = Some(g);
                }
            }
            c
        })
    }

    /// 写入/移除角色卡内嵌契约(extensions.nlkaleido),其余 data_raw 字段保留。
    /// 契约按调用方给定的 JSON 原样存储(保留作者自定义字段);
    /// 结构校验由调用方(契约 API 的 parse_contract)前置完成,此处只管落库。
    /// 读改写经 `character_data::update_data_raw` 在同一写锁事务内完成(防丢更新)。
    pub fn set_embedded_contract(&self, id: &str, contract: Option<&Value>) -> Option<()> {
        let changed = crate::services::character_data::update_data_raw(&self.db, id, |data_raw| {
            let obj = data_raw
                .as_object_mut()
                .ok_or_else(|| "角色卡 data_raw 不是对象".to_string())?;
            match contract {
                Some(c) => {
                    let ext = obj
                        .entry("extensions")
                        .or_insert_with(|| Value::Object(Default::default()));
                    ext.as_object_mut()
                        .ok_or_else(|| "extensions 不是对象".to_string())?
                        .insert("nlkaleido".into(), c.clone());
                }
                None => {
                    if let Some(ext) = obj.get_mut("extensions") {
                        if let Some(ext_obj) = ext.as_object_mut() {
                            ext_obj.remove("nlkaleido");
                        }
                    }
                }
            }
            Ok(())
        })
        .ok()?;
        changed.then_some(())
    }

    /// 复制角色卡（深拷贝 data_raw、头像与文件，名称自动追加 `（副本）`，落库新 UUID）。
    pub fn duplicate(&self, id: &str) -> Option<Result<CharacterRecord, String>> {
        let src = self.get(id)?;
        let new_id = Uuid::new_v4().to_string();
        let base_name = if src.chara_name.trim().is_empty() {
            src.name.trim()
        } else {
            src.chara_name.trim()
        };
        let new_chara_name = format!("{base_name}（副本）");
        let mut data_raw = src.data_raw.unwrap_or_else(|| {
            serde_json::json!({
                "spec": "chara_card_v2",
                "spec_version": "1.0",
                "name": new_chara_name,
                "description": src.description,
            })
        });
        if let Some(obj) = data_raw.as_object_mut() {
            obj.insert("name".into(), Value::String(new_chara_name.clone()));
            if let Some(data_obj) = obj.get_mut("data").and_then(|v| v.as_object_mut()) {
                data_obj.insert("name".into(), Value::String(new_chara_name.clone()));
            }
        }

        let file_path = self
            .data_dir
            .join("characters")
            .join(format!("{new_id}.json"));
        let json_str = serde_json::to_string_pretty(&data_raw).unwrap_or_else(|_| "{}".into());
        if let Err(e) = std::fs::write(&file_path, json_str.as_bytes()) {
            return Some(Err(format!("写入副本角色文件失败: {e}")));
        }

        let new_avatar_path = src
            .avatar_path
            .as_deref()
            .and_then(|av| resolve_existing_file(&self.data_dir, "avatars", av))
            .and_then(|src_path| {
                let ext = src_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .filter(|e| !e.is_empty())
                    .unwrap_or("png");
                let dst = self
                    .data_dir
                    .join("avatars")
                    .join(format!("{new_id}.{ext}"));
                std::fs::copy(&src_path, &dst)
                    .ok()
                    .map(|_| dst.to_string_lossy().to_string())
            });

        let created_at = now_iso();
        let derived = character_derived::compute_derived_json(&data_raw);
        let raw_compact = serde_json::to_string(&data_raw).unwrap_or_else(|_| "{}".into());
        let insert_res = self.db.write().execute(
            "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at, derived_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                new_id,
                new_chara_name,
                new_chara_name,
                src.description,
                file_path.to_string_lossy(),
                new_avatar_path.as_deref(),
                raw_compact,
                created_at,
                derived
            ],
        );
        if let Err(e) = insert_res {
            return Some(Err(format!("写入副本数据库失败: {e}")));
        }
        Some(
            self.get(&new_id)
                .ok_or_else(|| "读取角色副本失败".to_string()),
        )
    }

    /// 删除:删库记录 + 删原文件与头像文件,级联删会话/消息
    pub fn delete(&self, id: &str) -> bool {
        let Some(rec) = self.get(id) else {
            return false;
        };
        let conn = self.db.write();
        // UNDOFIX2-L1:undo_snapshots 刻意不带外键(恢复要按 payload 判语义),sessions 被
        // `characters ON DELETE CASCADE` 删掉后快照会成为孤儿行。必须在删角色**之前**
        // 按该角色全部会话 id 清一次——删完就查不到 session_id 了。
        if let Err(e) = conn.execute(
            "DELETE FROM undo_snapshots WHERE session_id IN (
               SELECT id FROM sessions WHERE character_id = ?1
             )",
            params![id],
        ) {
            tracing::warn!(op = "undo_snapshots character prune", error = %e, "删除角色时清理回退快照失败");
        }
        if conn
            .execute("DELETE FROM characters WHERE id = ?1", params![id])
            .map(|n| n > 0)
            .unwrap_or(false)
        {
            drop(conn);
            remove_stored_or_relocated(&self.data_dir, "characters", &rec.file_path);
            if let Some(av) = &rec.avatar_path {
                remove_stored_or_relocated(&self.data_dir, "avatars", av);
            }
            true
        } else {
            false
        }
    }
}

fn resolve_existing_file(data_dir: &Path, subdir: &str, stored_path: &str) -> Option<PathBuf> {
    if stored_path.trim().is_empty() {
        return None;
    }
    let direct = Path::new(stored_path);
    if direct.is_file() {
        return Some(direct.to_path_buf());
    }
    let name = stored_path
        .rsplit(['/', '\\'])
        .next()
        .filter(|n| !n.is_empty() && *n != "." && *n != "..")?;
    let relocated = data_dir.join(subdir).join(name);
    relocated.is_file().then_some(relocated)
}

/// 删除角色卡关联文件:优先尝试库中记录路径;不存在时提取跨平台 basename 回退到
/// `data_dir/<subdir>/<basename>`,兼容便携目录整体迁移或跨系统分隔符差异。
fn remove_stored_or_relocated(data_dir: &Path, subdir: &str, stored_path: &str) {
    if stored_path.trim().is_empty() {
        return;
    }
    let direct = Path::new(stored_path);
    if direct.is_file() && std::fs::remove_file(direct).is_ok() {
        return;
    }
    if let Some(name) = stored_path
        .rsplit(['/', '\\'])
        .next()
        .filter(|n| !n.is_empty() && *n != "." && *n != "..")
    {
        let relocated = data_dir.join(subdir).join(name);
        let _ = std::fs::remove_file(relocated);
    }
}

/// 扩展名:原文件扩展名小写;空则按魔数(0x89 → .png,否则 .json)
fn detect_ext(original_name: &str, buffer: &[u8]) -> String {
    if let Some(pos) = original_name.rfind('.') {
        let ext = original_name[pos..].to_lowercase();
        if ext.len() > 1 && ext.len() <= 8 && !ext.contains(' ') {
            return ext;
        }
    }
    if buffer.first() == Some(&0x89) {
        ".png".to_string()
    } else {
        ".json".to_string()
    }
}

fn strip_ext(name: &str) -> String {
    if let Some(pos) = name.rfind('.') {
        name[..pos].to_string()
    } else {
        name.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::db::Db;
    use crate::utils::test_support::TempDataDir;

    #[test]
    fn delete_cleans_up_files_after_data_dir_relocation() {
        let dir = TempDataDir::new("char-relocated-del");
        let db = Arc::new(Db::open(&dir.join("kedai.db"), &dir).unwrap());
        let svc = CharacterService::new(db.clone(), dir.path().to_path_buf());
        let card_file = dir.join("characters").join("c1.json");
        let avatar_file = dir.join("avatars").join("c1.png");
        std::fs::write(&card_file, r#"{"name":"阿绫"}"#).unwrap();
        std::fs::write(&avatar_file, b"png").unwrap();

        db.write()
            .execute(
                "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at) \
                 VALUES ('c1', 'aling', '阿绫', '', 'Z:\\old\\data\\characters\\c1.json', '/old/data/avatars/c1.png', '{}', '2026-12-04')",
                [],
            )
            .unwrap();

        assert!(svc.delete("c1"));
        assert!(!card_file.exists(), "搬移后的角色卡文件应按 basename 清理");
        assert!(!avatar_file.exists(), "搬移后的头像文件应按 basename 清理");
    }

    #[test]
    fn update_with_tags_and_duplicate_preserve_card_and_avatar() {
        let dir = TempDataDir::new("char-tags-dup");
        let db = Arc::new(Db::open(&dir.join("kedai.db"), &dir).unwrap());
        let svc = CharacterService::new(db.clone(), dir.path().to_path_buf());
        let av_file = dir.join("avatars").join("c1.png");
        std::fs::write(&av_file, b"fake-png").unwrap();

        db.write()
            .execute(
                "INSERT INTO characters (id, name, chara_name, description, file_path, avatar_path, data_raw, created_at) \
                 VALUES ('c1', 'siren', '塞壬', '海之歌者', 'c1.json', ?1, '{\"name\":\"塞壬\",\"description\":\"海之歌者\",\"data\":{\"name\":\"塞壬\"}}', '2026-12-04')",
                params![av_file.to_string_lossy()],
            )
            .unwrap();

        let tags = vec!["奇幻".into(), "  深海  ".into(), "奇幻".into(), "".into()];
        let updated = svc
            .update_with_tags("c1", None, None, None, None, Some(&tags))
            .unwrap();
        let raw = updated.data_raw.unwrap();
        assert_eq!(raw["tags"], serde_json::json!(["奇幻", "深海"]));
        assert_eq!(raw["data"]["tags"], serde_json::json!(["奇幻", "深海"]));

        let copied = svc.duplicate("c1").unwrap().unwrap();
        assert_ne!(copied.id, "c1");
        assert_eq!(copied.chara_name, "塞壬（副本）");
        assert_eq!(copied.description, "海之歌者");
        let copied_av = copied.avatar_path.expect("副本应继承头像文件");
        assert!(Path::new(&copied_av).is_file());
    }
}
