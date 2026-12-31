import type { PromptInjectConfig } from '../../api/types';
import type { Chat } from './menu';

export const builtinName = '默认预设';

// 发送时先应用角色绑定，再读取全局快照。库索引里的上次激活项在切回自带后仍可能存在。
export function globalPresetId(cfg: PromptInjectConfig | null): string | null {
  if (!cfg) return null;
  if (cfg.mode === 'st_preset') return cfg.st_preset ? cfg.active_preset_id || null : '';
  // 旧版的楼层和简单规则只保留在原文件。与服务端一致，未选用酒馆预设时显示内置项。
  return '';
}

export function currentPreset(chat: Chat) {
  const bound = chat.activeCharPresetId.value;
  const cfg = chat.store.promptInject;
  const id = bound || globalPresetId(cfg);
  if (id === '') return { id, name: builtinName };
  const name = chat.presetList.value.find(item => item.id === id)?.name.trim();
  const fallback = !bound && cfg?.mode === 'st_preset' ? cfg.st_preset?.name : '';
  return { id, name: name || fallback || (cfg && !bound ? '已导入预设' : '预设') };
}
