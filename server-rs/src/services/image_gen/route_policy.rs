// SFW / NSFW 智能分流路由策略（Milestone B 核心，接入统一调度管线）。
//
// 判据优先级：
//   1. 用户本次请求显式指定了 profile_id → 永远尊重用户手动选择；
//   2. 未开启分流开关 → 走 active_profile_id；
//   3. 副 API 析图已给出 rating ("nsfw" / "sfw") → 按分级选对应 Profile；
//   4. 否则按敏感关键词表扫描场景与提示词兜底判定。
use super::config::{ImageGenConfig, ImageGenProfile};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteDecision {
    pub profile_id: String,
    pub rating: String,
    pub routed_by_policy: bool,
}

pub fn decide_profile(
    cfg: &ImageGenConfig,
    explicit_profile_id: Option<&str>,
    director_rating: Option<&str>,
    prompt_and_scene: &str,
) -> Result<(ImageGenProfile, RouteDecision), String> {
    let rating = infer_rating(cfg, director_rating, prompt_and_scene);

    if let Some(pid) = explicit_profile_id.map(str::trim).filter(|s| !s.is_empty()) {
        // 显式选择的引擎已经删除时，禁止回退到另一个可能收费的默认引擎。
        let profile = cfg
            .profiles
            .iter()
            .find(|p| p.id == pid)
            .cloned()
            .ok_or_else(|| "所选生图引擎已不存在，请重新选择。".to_string())?;
        return Ok((
            profile.clone(),
            RouteDecision {
                profile_id: profile.id,
                rating,
                routed_by_policy: false,
            },
        ));
    }

    if cfg.routing.enabled {
        let target_id = if rating == "nsfw" {
            cfg.routing.nsfw_profile_id.trim()
        } else {
            cfg.routing.sfw_profile_id.trim()
        };
        if !target_id.is_empty() {
            if let Some(profile) = cfg.profiles.iter().find(|p| p.id == target_id).cloned() {
                return Ok((
                    profile.clone(),
                    RouteDecision {
                        profile_id: profile.id,
                        rating,
                        routed_by_policy: true,
                    },
                ));
            }
            return Err("分流指定的生图引擎已不存在，请到生图工作台重新选择。".into());
        }
    }

    let profile = cfg
        .active_profile()
        .cloned()
        .ok_or_else(|| "尚未配置任何生图引擎".to_string())?;
    Ok((
        profile.clone(),
        RouteDecision {
            profile_id: profile.id,
            rating,
            routed_by_policy: false,
        },
    ))
}

pub fn infer_rating(
    cfg: &ImageGenConfig,
    director_rating: Option<&str>,
    prompt_and_scene: &str,
) -> String {
    if let Some(r) = director_rating {
        let lower = r.trim().to_ascii_lowercase();
        if lower == "nsfw" || lower == "sfw" {
            return lower;
        }
    }
    let hay = prompt_and_scene.to_ascii_lowercase();
    for kw in cfg.routing.nsfw_keywords.split([',', '，', ';', '\n']) {
        let k = kw.trim().to_ascii_lowercase();
        if !k.is_empty() && hay.contains(&k) {
            return "nsfw".to_string();
        }
    }
    "sfw".to_string()
}
