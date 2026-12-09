// 显示层正则的**合并口径**(IMPHUB ⑥,2026-10-09):全局库 + 角色卡级正则。
//
// 顺序契约(与后端 services/regex_service.rs 模块头、docs/契约-协议与配置.md 同源):
// **全局在前、卡级在后**——卡级更具体,后应用覆盖全局同型替换。
//
// 单独成 L1 纯函数模块的两个理由:
//   ① 合并被两处消费(stores/character 的授权哈希 + components/ChatWindow 的渲染),
//      复制实现必然漂移;
//   ② 缓存键闸门:授权哈希(scriptAuthorization.hashRegexScripts)与渲染缓存键
//      (renderCache.buildScriptBlocksKey 经 currentScriptHash)都必须覆盖全局库,
//      否则「改了全局正则不重渲染」——合并点收敛成一个函数,闸门才只有一处。
import type { RegexScript } from '../api';

/**
 * 合并全局正则、当前生效 ST 预设专属正则与卡级正则（全局 → 预设 → 卡级）。
 *
 * - 无全局与预设正则时**返回原卡级数组引用**（与历史行为逐字节一致，不引入额外哈希抖动）；
 * - 携带预设专属正则时按 `(script_name, find_regex)` 去重：若先出现的是停用项而后出现的是启用项，
 *   保留启用项，避免全局库残留的停用旧副本误吞预设/角色卡里正在启用的同名正则。
 */
export function mergedRegexScripts(
  global: readonly RegexScript[] | null | undefined,
  card: readonly RegexScript[] | null | undefined,
  preset?: readonly RegexScript[] | null,
): RegexScript[] {
  const g = global ?? [];
  const p = preset ?? [];
  const c = card ?? [];
  if (g.length === 0 && p.length === 0) return c as RegexScript[];
  if (p.length === 0 && c.length === 0) return [...g];
  const seenIndex = new Map<string, number>();
  const out: RegexScript[] = [];
  for (const s of [...g, ...p, ...c]) {
    const key = `${(s.script_name ?? '').trim().toLowerCase()}\u0001${s.find_regex ?? ''}`;
    const existingIdx = seenIndex.get(key);
    if (existingIdx !== undefined) {
      if (!out[existingIdx].enabled && s.enabled) {
        out[existingIdx] = s;
      }
      continue;
    }
    seenIndex.set(key, out.length);
    out.push(s);
  }
  return out;
}
