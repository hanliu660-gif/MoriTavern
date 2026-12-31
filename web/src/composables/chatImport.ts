import { readChatMessages, checkTransferFile } from '../utils/transferFiles';
import * as api from '../api';
import type { ConfirmOptions } from './useFeedback';

export interface ImportOwner {
  characterId: string;
  name: string;
  replace?: { id: string; title: string; count: number };
}

// 后端分两次写入。第二次响应丢失时，不能假定没写入并删除可能已成功的会话。
export async function writeNewChat(
  characterId: string, title: string, write: (id: string) => Promise<{ imported: number }>,
) {
  const session = await api.createSession(characterId, title);
  try {
    const { imported } = await write(session.id);
    return { imported, id: session.id };
  } catch (err) {
    throw new Error(`已新建「${title}」，导入未能确认。请先检查该会话再重试。\n${(err as Error).message}`, { cause: err });
  }
}

export async function importSessionFile(
  file: Pick<File, 'text' | 'name'>, target: ImportOwner, requestConfirmation: (opts: ConfirmOptions) => Promise<boolean>,
) {
  checkTransferFile(file.name);
  const text = (await file.text()).trim();
  if (!text) throw new Error('文件为空，请重新选择。');
  let write: (id: string) => Promise<{ imported: number }>;
  if (api.isJsonlChatText(text, file.name)) {
    write = id => api.importChatJsonl(id, text);
  } else {
    let data: unknown;
    try { data = JSON.parse(text); } catch { throw new Error('请选择聊天 JSON 或酒馆 .jsonl 文件。'); }
    const rows = readChatMessages(data);
    if (!rows) {
      throw new Error('没有找到有效消息。请选择聊天 JSON 或酒馆 .jsonl 文件。');
    }
    write = id => api.importChat(id, rows);
  }
  const old = target.replace;
  const title = old?.title || `导入 · ${file.name.replace(/\.[^.]+$/, '')}`;
  if (!await requestConfirmation(old ? {
    title: '覆盖导入会话记录',
    message: `用「${file.name}」替换角色「${target.name}」的会话「${title}」中全部 ${old.count} 条消息？其他会话保留。此操作无法撤销。`,
    confirmText: '确认覆盖导入', danger: true,
  } : {
    title: '导入为新会话',
    message: `为「${target.name}」新建「${title}」，导入「${file.name}」。已有会话保留。`,
    confirmText: '新建并导入',
  })) return;
  const result = old ? { ...await write(old.id), id: old.id } : await writeNewChat(target.characterId, title, write);
  return { title, id: result.id, count: result.imported };
}
