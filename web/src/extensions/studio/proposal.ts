import type { PackageFile } from '../contract';
import type { StudioPrompt, StudioTurn } from '../studio-contract';
import { checkFileSet, fileKind, isObject, requiredFile, utf8Bytes } from './files';

export const AI_FILE_BYTES = 96 * 1024;
export interface ReviewedEdit {
  path: string;
  kind: 'added' | 'changed' | 'removed';
  before: string;
  after: string;
}
export interface Review {
  summary: string;
  edits: ReviewedEdit[];
  files: PackageFile[];
}

export function buildPrompt(
  instruction: string, files: PackageFile[], selected: string[], history: StudioTurn[],
): StudioPrompt {
  const text = instruction.trim();
  if (!text) throw new Error('请先描述希望插件做什么。');
  if (text.length > 4000) throw new Error('请将本次需求缩短到 4000 字以内。');
  const context = files.filter(f => selected.includes(f.path) && f.text !== undefined)
    .map(f => ({ path: f.path, text: f.text ?? '' }));
  if (context.reduce((sum, f) => sum + utf8Bytes(f.text), 0) > AI_FILE_BYTES) {
    throw new Error('选中的文本超过 96 KiB，请减少发送的文件。');
  }
  return { instruction: text, files: context, history: history.slice(-6).map(t => ({ role: t.role, text: t.text })) };
}

/** 只生成只读候选，绝不执行或写入原始文件。新文本可创建，已有内容必须属于本次明确选择。 */
export function reviewProposal(files: PackageFile[], selected: string[], input: unknown): Review {
  if (!isObject(input) || Object.keys(input).length !== 2 || typeof input.summary !== 'string'
      || !input.summary.trim() || input.summary.length > 1000 || !Array.isArray(input.changes)
      || !input.changes.length || input.changes.length > 8) {
    throw new Error('提案需要简短说明和 1 至 8 个文件改动。请缩小需求后重试。');
  }
  const edits: ReviewedEdit[] = [];
  const seen = new Set<string>();
  const allowed = new Set(selected);
  const candidate = new Map(files.map(f => [f.path, { ...f }]));
  let bytes = 0;
  for (const change of input.changes) {
    if (!isObject(change) || Object.keys(change).length !== 2 || typeof change.path !== 'string'
        || (typeof change.text !== 'string' && change.remove !== true)) {
      throw new Error('提案含不支持的操作，只能提交文本改动。');
    }
    const path = change.path;
    if (fileKind(path) !== 'text') throw new Error('AI 不能写入二进制资源。');
    if (seen.has(path.toLowerCase())) throw new Error('同一提案重复修改了 ' + path + '。');
    seen.add(path.toLowerCase());
    const old = candidate.get(path);
    if (old && !allowed.has(path)) throw new Error('提案涉及未选择的文件 ' + path + '。');
    if (change.remove === true) {
      if (!old || requiredFile(path)) throw new Error('不能删除 ' + path + '。');
      candidate.delete(path);
      edits.push({ path, before: old.text ?? '', after: '', kind: 'removed' });
    } else if (typeof change.text === 'string') {
      if (old && change.text === old.text) continue;
      bytes += utf8Bytes(change.text);
      if (bytes > AI_FILE_BYTES) throw new Error('AI 生成的文本超过 96 KiB，请分成多次修改。');
      edits.push({ path, before: old?.text ?? '', after: change.text, kind: old ? 'changed' : 'added' });
      candidate.set(path, { path, text: change.text });
    }
  }
  if (!edits.length) throw new Error('本次没有实际改动。');
  const next = [...candidate.values()];
  checkFileSet(next, true);
  return { summary: input.summary.trim(), edits, files: next };
}

interface DiffLine { kind: 'same' | 'added' | 'removed'; line: string }

/** 文件过长时回退到完整前后文本，避免构建无界的二次方矩阵。 */
export function diffLines(before: string, after: string): DiffLine[] | null {
  const a = before ? before.split('\n') : [];
  const b = after ? after.split('\n') : [];
  if (a.length * b.length > 90_000 || a.length + b.length > 700) return null;
  const lengths = Array.from({ length: a.length + 1 }, () => new Uint16Array(b.length + 1));
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      lengths[i][j] = a[i] === b[j]
        ? 1 + lengths[i + 1][j + 1]
        : Math.max(lengths[i + 1][j], lengths[i][j + 1]);
    }
  }
  const result: DiffLine[] = [];
  let i = 0;
  let j = 0;
  while (i < a.length || j < b.length) {
    if (a[i] === b[j]) {
      result.push({ kind: 'same', line: a[i++] });
      j++;
    } else if (i < a.length && (j === b.length || lengths[i + 1][j] >= lengths[i][j + 1])) {
      result.push({ kind: 'removed', line: a[i++] });
    } else {
      result.push({ kind: 'added', line: b[j++] });
    }
  }
  return result;
}
