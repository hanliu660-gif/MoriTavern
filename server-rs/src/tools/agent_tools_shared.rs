use super::registry::ToolRegistry;
use crate::models::types::{ToolContext, ToolDefinition};
use serde_json::{json, Value};
use std::sync::Arc;

pub(super) fn random_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0),
    );
    h.write_u64(0x9E37_79B9_7F4A_7C15);
    h.finish()
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// [min, max] 闭区间整数
    fn range(&mut self, min: i64, max: i64) -> i64 {
        if max <= min {
            return min;
        }
        let span = (max as i128 - min as i128 + 1) as u128;
        (min as i128 + (self.next() as u128 % span) as i128) as i64
    }
}

// ==================== role:创建随机数(骰子) ====================
pub(super) fn register_role(registry: &ToolRegistry) {
    registry.register(
        ToolDefinition {
            name: "role".into(),
            description: "创建随机数/掷骰子。支持两种模式:骰子(sides=面数,count=次数,如 1d20)或范围(min/max)。".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "sides": { "type": "integer", "description": "骰子面数(默认 20)" },
                    "count": { "type": "integer", "description": "骰子次数(默认 1,上限 100)" },
                    "min": { "type": "integer", "description": "范围模式最小值" },
                    "max": { "type": "integer", "description": "范围模式最大值" }
                }
            }),
        },
        Arc::new(|args: Value, _ctx: ToolContext| {
            Box::pin(async move {
                let mut rng = Rng(random_u64());
                let sides = args.get("sides").and_then(|v| v.as_i64()).unwrap_or(20);
                let count = args.get("count").and_then(|v| v.as_i64()).unwrap_or(1).clamp(1, 100);
                let mut rolls: Vec<i64> = Vec::new();
                let mut total: i64 = 0;
                if let (Some(min), Some(max)) = (
                    args.get("min").and_then(|v| v.as_i64()),
                    args.get("max").and_then(|v| v.as_i64()),
                ) {
                    if max < min {
                        return Err("min 不能大于 max".into());
                    }
                    for _ in 0..count {
                        let r = rng.range(min, max);
                        rolls.push(r);
                        total = total.checked_add(r).ok_or("骰子总和超出整数范围")?;
                    }
                } else {
                    if sides <= 1 {
                        return Err("sides 必须大于 1".into());
                    }
                    for _ in 0..count {
                        let r = rng.range(1, sides);
                        rolls.push(r);
                        total = total.checked_add(r).ok_or("骰子总和超出整数范围")?;
                    }
                }
                Ok(json!({ "rolls": rolls, "total": total, "count": count }).to_string())
            })
        }),
    );
}

#[cfg(test)]
#[path = "agent_tools_tests.rs"]
mod tests;
