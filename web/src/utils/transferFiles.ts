import type { StMessage } from '../api';

export function checkTransferFile(name: string): void {
  if (/\.db$/i.test(name.trim())) throw new Error('不支持 .db 数据库文件。请选择导出的文件或酒馆备份 ZIP。');
}

export class LocalImportError extends Error {}

/** 仅查看文件开头，文件内容与系统路径都不显示到错误提示中。 */
export async function readImportHeader(file: File): Promise<Uint8Array> {
  if (/\.(url|webloc|lnk)$/i.test(file.name.trim()) || file.type === 'text/uri-list') {
    throw new LocalImportError('选中的是链接。请从有权访问的来源下载原文件，再选择本机文件。');
  }
  const empty = '文件是空的。请确认下载已完成，再选择原文件。';
  if (!file.size) throw new LocalImportError(empty);
  let bytes: Uint8Array;
  try {
    bytes = new Uint8Array(await file.slice(0, 512).arrayBuffer());
  } catch {
    throw new LocalImportError('读取文件失败。请确认文件仍在本机，并从系统文件选择器重新选择。');
  }
  if (!bytes.length) throw new LocalImportError(empty);
  const prefix = new TextDecoder().decode(bytes).trimStart();
  if (/^<(?:!doctype\s+html\b|html\b|head\b|body\b)/i.test(prefix)) {
    throw new LocalImportError('选中的是网页。请检查原站的下载权限，保存作品原文件后再导入。');
  }
  return bytes;
}

export function readChatMessages(data: unknown): StMessage[] | null {
  const rows = Array.isArray(data) ? data : (data as { messages?: unknown } | null)?.messages;
  if (!Array.isArray(rows) || !rows.length || rows.some(m =>
    !m || !['user', 'assistant', 'system'].includes(m.role) || typeof m.content !== 'string')) return null;
  return rows;
}
