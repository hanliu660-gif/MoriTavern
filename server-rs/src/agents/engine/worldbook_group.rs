// ST 世界书包含组竞争(worldinfo.group.competition):
// 两阶段过滤(定时效果裁决 → 组评分) + 五种结局(已有粘性 / 组已激活 / 单条跳过 / 组内优先取最高 order / 加权随机)。
use std::collections::{HashMap, HashSet};

use crate::parsing::world_book::WorldEntry;

/// 本轮参与包含组竞争的候选项信息
#[derive(Debug, Clone)]
pub(crate) struct GroupCandidate {
    pub idx: usize,
    pub sticky_active: bool,
    pub cooldown_active: bool,
    pub delay_active: bool,
    pub match_score: usize,
}

/// 解析逗号分隔的组名列表(去空白、丢空段)
pub(crate) fn split_groups(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// 对本轮新激活的候选项执行 ST 三阶段包含组竞争,返回存活的 entry 下标集合。
/// `already_activated_groups`:更早轮次已激活条目的完整 `entry.st.group` 字符串集合(与上游 ST 全等判定一致)。
/// `roll_fn`:给定 total_weight > 0,返回落在 `[0.0, total_weight)` 的随机浮点值。
pub(crate) fn resolve_inclusion_groups<F>(
    entries: &[WorldEntry],
    candidates: &[GroupCandidate],
    already_activated_groups: &HashSet<String>,
    global_group_scoring: bool,
    mut roll_fn: F,
) -> HashSet<usize>
where
    F: FnMut(f64) -> f64,
{
    let mut alive: HashSet<usize> = candidates.iter().map(|c| c.idx).collect();
    let cand_by_idx: HashMap<usize, &GroupCandidate> =
        candidates.iter().map(|c| (c.idx, c)).collect();

    // 收集所有涉及的组名(保持首次出现顺序,确保先处理的组先裁决)
    let mut group_order: Vec<String> = Vec::new();
    let mut group_seen: HashSet<String> = HashSet::new();
    for c in candidates {
        for g in split_groups(&entries[c.idx].st.group) {
            if group_seen.insert(g.clone()) {
                group_order.push(g);
            }
        }
    }

    for group_name in group_order {
        // 取出仍存活且属于该组的成员(保持粘性优先,其次原序)
        let mut members: Vec<usize> = candidates
            .iter()
            .filter(|c| alive.contains(&c.idx))
            .filter(|c| {
                split_groups(&entries[c.idx].st.group)
                    .iter()
                    .any(|g| g == &group_name)
            })
            .map(|c| c.idx)
            .collect();
        if members.is_empty() {
            continue;
        }
        members.sort_by_key(|&idx| (!cand_by_idx[&idx].sticky_active, idx));

        // ===== 阶段一:定时效果裁决 =====
        let mut has_sticky = false;
        if members.iter().any(|&idx| cand_by_idx[&idx].sticky_active) {
            has_sticky = true;
            for &idx in &members {
                if !cand_by_idx[&idx].sticky_active {
                    alive.remove(&idx);
                }
            }
            members.retain(|idx| alive.contains(idx));
        } else {
            for &idx in &members {
                let c = cand_by_idx[&idx];
                if c.cooldown_active || c.delay_active {
                    alive.remove(&idx);
                }
            }
            members.retain(|idx| alive.contains(idx));
        }

        // ===== 阶段二:组评分 =====
        let any_scoring =
            global_group_scoring || members.iter().any(|&idx| entries[idx].st.use_group_scoring);
        if !has_sticky && any_scoring && members.len() > 1 {
            // 门槛算组内**全部成员**(含未声明评分的条目,对齐 ST 契约)
            let max_score = members
                .iter()
                .map(|&idx| cand_by_idx[&idx].match_score)
                .max()
                .unwrap_or(0);
            for &idx in &members {
                let uses_scoring = global_group_scoring || entries[idx].st.use_group_scoring;
                if uses_scoring && cand_by_idx[&idx].match_score < max_score {
                    alive.remove(&idx);
                }
            }
            members.retain(|idx| alive.contains(idx));
        }

        // ===== 阶段三:五种结局(按序短路) =====
        // 1) 已有粘性 → 跳过
        if has_sticky {
            continue;
        }
        // 2) 更早轮次已激活集合中存在自身 group 字段与 group_name 全等者 → 本组全部删除
        if already_activated_groups.contains(&group_name) {
            for &idx in &members {
                alive.remove(&idx);
            }
            continue;
        }
        // 3) 组长度 ≤ 1 → 跳过
        if members.len() <= 1 {
            continue;
        }
        // 4) 组内存在 group_override → 最高 order 胜出(其余删)
        if members.iter().any(|&idx| entries[idx].st.group_override) {
            let winner = members
                .iter()
                .copied()
                .max_by_key(|&idx| (entries[idx].st.group_override, entries[idx].order))
                .unwrap_or(members[0]);
            for &idx in &members {
                if idx != winner {
                    alive.remove(&idx);
                }
            }
            continue;
        }
        // 5) 加权随机选 1 胜出
        let total_weight: f64 = members
            .iter()
            .map(|&idx| entries[idx].st.group_weight.clamp(1, 10000) as f64)
            .sum();
        let target = roll_fn(total_weight).clamp(0.0, total_weight);
        let mut acc = 0.0;
        let mut winner = members[members.len() - 1];
        for &idx in &members {
            acc += entries[idx].st.group_weight.clamp(1, 10000) as f64;
            if target <= acc {
                winner = idx;
                break;
            }
        }
        for &idx in &members {
            if idx != winner {
                alive.remove(&idx);
            }
        }
    }

    alive
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parsing::world_book_match::WorldStFlags;

    fn entry_in_group(
        id: i64,
        group: &str,
        order: i64,
        weight: i64,
        over: bool,
        score: bool,
    ) -> WorldEntry {
        WorldEntry {
            id,
            comment: format!("e{id}"),
            keys: vec!["k".into()],
            keys_secondary: vec![],
            regex: None,
            use_regex: false,
            content: format!("c{id}"),
            constant: false,
            enabled: true,
            position: 0,
            depth: 4,
            scan_depth: None,
            order,
            case_sensitive: false,
            sticky: 0,
            cooldown: 0,
            probability: 100,
            use_probability: false,
            role: None,
            decorators: vec![],
            st: WorldStFlags {
                group: group.to_string(),
                group_override: over,
                group_weight: weight,
                use_group_scoring: score,
                ..Default::default()
            },
        }
    }

    #[test]
    fn group_override_picks_highest_order_and_weighted_random_picks_one() {
        let entries = vec![
            entry_in_group(1, "weather", 10, 100, true, false),
            entry_in_group(2, "weather", 50, 100, true, false),
            entry_in_group(3, "mood", 10, 20, false, false),
            entry_in_group(4, "mood", 20, 80, false, false),
        ];
        let cands = vec![
            GroupCandidate {
                idx: 0,
                sticky_active: false,
                cooldown_active: false,
                delay_active: false,
                match_score: 1,
            },
            GroupCandidate {
                idx: 1,
                sticky_active: false,
                cooldown_active: false,
                delay_active: false,
                match_score: 1,
            },
            GroupCandidate {
                idx: 2,
                sticky_active: false,
                cooldown_active: false,
                delay_active: false,
                match_score: 1,
            },
            GroupCandidate {
                idx: 3,
                sticky_active: false,
                cooldown_active: false,
                delay_active: false,
                match_score: 1,
            },
        ];
        // roll=50.0 -> mood 总重 100,idx 2 占 20,idx 3 占 20..=100 → idx 3 胜
        let alive = resolve_inclusion_groups(&entries, &cands, &HashSet::new(), false, |_| 50.0);
        assert!(
            alive.contains(&1) && !alive.contains(&0),
            "weather 应由 order=50 胜出"
        );
        assert!(
            alive.contains(&3) && !alive.contains(&2),
            "mood 应由 weight=80 胜出"
        );
    }

    #[test]
    fn group_scoring_and_sticky_stage1_match_st_contract() {
        let entries = vec![
            entry_in_group(1, "g1", 10, 100, false, true),
            entry_in_group(2, "g1", 20, 100, false, false), // 未声明评分但分数最高=3 → 把门槛抬到 3,淘汰条目 1!
            entry_in_group(3, "g2", 10, 100, false, false),
            entry_in_group(4, "g2", 20, 100, true, false),
        ];
        let cands = vec![
            GroupCandidate {
                idx: 0,
                sticky_active: false,
                cooldown_active: false,
                delay_active: false,
                match_score: 1,
            },
            GroupCandidate {
                idx: 1,
                sticky_active: false,
                cooldown_active: false,
                delay_active: false,
                match_score: 3,
            },
            GroupCandidate {
                idx: 2,
                sticky_active: true,
                cooldown_active: false,
                delay_active: false,
                match_score: 1,
            },
            GroupCandidate {
                idx: 3,
                sticky_active: false,
                cooldown_active: false,
                delay_active: false,
                match_score: 1,
            },
        ];
        let alive = resolve_inclusion_groups(&entries, &cands, &HashSet::new(), false, |_| 0.0);
        assert!(
            !alive.contains(&0) && alive.contains(&1),
            "g1 评分门槛淘汰低分项"
        );
        assert!(
            alive.contains(&2) && !alive.contains(&3),
            "g2 阶段一粘性优先,剔除其余项"
        );
    }
}
