import { downloadCharacterPng } from '../../api/characterHub';
import { fetchCleanChatExport } from '../../api/phase3';
import { exportChat, exportChatJsonl } from '../../api/sessions';
import type { CharacterRecord } from '../../api';
import { reportExportSuccess } from '../../composables/useExportFeedback';
import {
  sanitizeExportFileName, saveExportFile, saveHtmlFile, saveJsonlFile, saveMarkdownFile,
} from '../../exportFile';
import type { ChatFormat, HubSession } from './useHubSessions';

export async function exportCardPng(card: CharacterRecord) {
  const result = await downloadCharacterPng(card.id, card.chara_name || card.name);
  if (result.saved) reportExportSuccess(result, '已导出角色卡 PNG（V2/V3 兼容）');
}

export async function exportCardJson(
  card: CharacterRecord,
  load: (id: string) => Promise<CharacterRecord | null>,
  current: () => boolean,
) {
  // 标签或设定刚保存时，旧详情可能已失效。只使用当前目标的完整回执。
  const detail = await load(card.id);
  if (!current()) return;
  const payload = detail?.data_raw;
  if (detail?.id !== card.id || !payload || typeof payload !== 'object' || Array.isArray(payload) || !Object.keys(payload).length) {
    throw new Error('角色卡详情不完整，请重试。');
  }
  const fileName = `${sanitizeExportFileName(card.chara_name || card.name || 'character', 'character')}.json`;
  const result = await saveExportFile(fileName, JSON.stringify(payload, null, 2));
  if (result.saved) reportExportSuccess(result, '已导出角色卡 JSON');
}

export async function exportHubSession(s: Pick<HubSession, 'id' | 'character_name' | 'title'>, format: ChatFormat) {
  const name = sanitizeExportFileName(`${s.character_name || '角色'}-${s.title || '会话'}`, 'chat');
  const res = format === 'jsonl'
    ? await saveJsonlFile(name + '.jsonl', await exportChatJsonl(s.id))
    : format === 'json'
      ? await saveExportFile(name + '.json', JSON.stringify(await exportChat(s.id), null, 2))
      : format === 'html'
        ? await saveHtmlFile(name + '-阅读版.html', await fetchCleanChatExport(s.id, format))
        : await saveMarkdownFile(name + '-阅读版.md', await fetchCleanChatExport(s.id, format));
  if (res.saved) reportExportSuccess(res, `已导出「${s.title}」.${format}`);
}
