import { jsonEqual } from './variables';

type Tree = Record<string, unknown>;
export const conflict = new Error('变量已有其他变更，无法安全重算，已保留现有进度。');
const tree = (x: unknown): x is Tree => !!x && typeof x === 'object' && !Array.isArray(x);

// 只把本条指令产生的差异合回当前进度。数组（包括带说明的变量叶子）作为整体处理。
export function mergeChanges(base: Tree, result: Tree, current: Tree, check: boolean): Tree {
  const out = { ...current };
  for (const key of new Set([...Object.keys(base), ...Object.keys(result)])) {
    const previous = base[key], next = result[key], value = current[key];
    if (jsonEqual(previous, next) || jsonEqual(value, next)) continue;
    if (tree(previous) && tree(next) && (!check || tree(value))) {
      out[key] = mergeChanges(previous, next, tree(value) ? value : {}, check);
      continue;
    }
    if (check && !jsonEqual(previous, value)) throw conflict;
    if (next === undefined) delete out[key];
    else out[key] = next;
  }
  return out;
}
