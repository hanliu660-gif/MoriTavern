import { ref } from 'vue';
import { toolGroups } from './menu';

const key = 'mori.volume.pins.1';
const initial = ['scriptPanel','worldBooks','quickReplies','memory'];
export const pinLimit = 6;
export const availableTools = toolGroups.flatMap(([, ids]) => ids.split(' '));

// 初次沿用快捷栏的顺序。旧演示将首个拼图按钮和正则管理合并到了 scripts。
export function readPins(saved: string | null, shortcuts: string[]): string[] {
  const valid = (ids: unknown[]) => [...new Set(ids.map(id => id === 'backup' || id === 'sync' ? 'data' : id === 'params' ? 'model' : id === 'trace' ? 'diagnostics' : id).filter((k): k is string =>
    typeof k === 'string' && availableTools.includes(k)))].slice(0, pinLimit);
  if (saved !== null) {
    try {
      const parsed: unknown = JSON.parse(saved);
      if (Array.isArray(parsed)) return valid(parsed);
    } catch { /* 损坏的旧偏好回退到快捷栏。 */ }
  }
  const ids = valid(shortcuts);
  if (ids.join() === 'scripts,worldBooks,quickReplies,memory') return [...initial];
  return ids.length ? ids : [...initial];
}

export function useToolPins() {
  const saved = ref<string | null>(null);
  const temporary = ref(false);
  try { saved.value = localStorage.getItem(key); } catch { temporary.value = true; }
  function save(ids: string[]) {
    saved.value = JSON.stringify(ids);
    try {
      localStorage.setItem(key, saved.value);
      temporary.value = false;
    } catch { temporary.value = true; }
  }
  return { saved, temporary, save };
}
