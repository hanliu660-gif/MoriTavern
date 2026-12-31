import type { StPresetDocument, StPromptOrderEntry } from '../api/types';
import { getPreset, updatePreset } from '../api/presets';
import { askConfirm, showToast } from './useFeedback';

type PanelPreset = StPresetDocument & { libraryId?: string };
type SwitchRequest = { presetId?: unknown; characterId?: unknown; changes?: unknown };

// 来自面板的消息只能建议改变现有开关。文案、预设编号、旧值及版本以宿主读取的原件为准。
export async function savePanelSwitches(
  raw: unknown,
  current: () => PanelPreset | null | undefined,
  characterId: string,
  refresh?: () => Promise<void> | void,
): Promise<boolean> {
  const doc = current();
  const id = doc?.libraryId;
  const req = raw as SwitchRequest | null;
  if (!doc || !id || req?.presetId !== id || req.characterId !== characterId ||
      !Array.isArray(req.changes) || !req.changes.length || req.changes.length > doc.prompt_order.length) return false;
  const changes: StPromptOrderEntry[] = [];
  const labels: string[] = [];
  const seen = new Set<string>();
  for (const item of req.changes) {
    if (typeof item?.identifier !== 'string' || !item.identifier || typeof item.enabled !== 'boolean') return false;
    const { identifier, enabled } = item;
    const rows = doc.prompt_order.filter(r => r.identifier === identifier);
    const prompts = doc.prompts.filter(p => p.identifier === identifier);
    if (seen.has(identifier) || rows.length !== 1 || prompts.length !== 1 || rows[0].enabled === enabled) return false;
    seen.add(identifier);
    labels.push((enabled ? '开启' : '关闭') + '「' + (prompts[0].name || identifier) + '」');
    changes.push({ identifier, enabled });
  }
  const expires = Date.now() + 110_000;
  try {
    const entry = await getPreset(id);
    if (current() !== doc || entry.id !== id || !Number.isSafeInteger(entry.updated_at) ||
        JSON.stringify(entry.document.prompt_order) !== JSON.stringify(doc.prompt_order) ||
        JSON.stringify(entry.document.prompts) !== JSON.stringify(doc.prompts)) {
      throw new Error('预设已变化');
    }
    if (!await askConfirm({
      title: '保存预设开关',
      message: labels.join('，') + '。使用「' + entry.name + '」的所有角色都会受影响。提示词正文保持不变。',
      confirmText: '允许本次修改',
    })) return false;
    if (current() !== doc || Date.now() >= expires) throw new Error('面板已失效');
    const result = await updatePreset(id, { switches: { character_id: characterId, updated_at: entry.updated_at, changes } });
    if (result?.ok !== true || result.preset?.id !== id ||
        !changes.every(change => result.preset.document.prompt_order.some(row =>
          row.identifier === change.identifier && row.enabled === change.enabled))) {
      throw new Error('开关未确认');
    }
    if (current() === doc) await refresh?.();
    return true;
  } catch {
    if (current() === doc) {
      showToast('未能确认预设开关的保存结果，请重新打开菜单核对。', 'error');
      await Promise.resolve(refresh?.()).catch(() => {});
    }
    return false;
  }
}
