import * as api from '../api';
import { openMvuDialog, type MvuDialogAction, type MvuPreview } from '../composables/useMvuDialog';
import { emitMvuEvent, MVU_EVENTS } from '../mvu/host';
import { mvuRetryBase, replayMvuRange } from '../mvu/historyReplay';
import { deepMergeVars, type MvuVars } from '../mvu/mvuStore';
import { mergeChanges } from '../mvu/mergeChanges';
import { unwrapStatTree } from '../mvu/unwrap';
import { computeDeltaData, jsonEqual } from '../mvu/variables';
import { broadcastMvuUpdate } from '../utils/sandboxBroadcast';
import type { useChatStore } from './chat';

type Chat = ReturnType<typeof useChatStore>;
type Tree = Record<string, unknown>;
const tree = (v: unknown): v is Tree => !!v && typeof v === 'object' && !Array.isArray(v);
const stale = '对话或授权已变化，请重新打开后再试。';

function summarize(oldTree: Tree, next: Tree) {
  const rows: NonNullable<MvuPreview['changes']> = [];
  const value = (v: unknown) => v === undefined ? '无' :
    (typeof v === 'string' ? v : JSON.stringify(v)).slice(0, 120) || '空';
  function visit(a: unknown, b: unknown, path: string) {
    if (jsonEqual(a, b)) return;
    if (tree(a) && tree(b)) {
      for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
        visit(a[k], b[k], path ? path + ' / ' + k : k);
      }
    } else {
      rows.push({ path, from: value(a), to: value(b) });
    }
  }
  visit(unwrapStatTree(oldTree), unwrapStatTree(next), '');
  return rows;
}

function volume(bytes: number) {
  return bytes < 1024 ? bytes + ' 字节' : (bytes / 1024).toFixed(1) + ' KB';
}

export async function runMvuHistory(
  action: MvuDialogAction, chat: Chat, cid: string, sid: string, last: number, current: () => boolean,
) {
  const { messages, mvuVariables: before, initVarEntries } = chat;
  const refs = messages.map(m => ({ id: m.id, content: m.content, extra: m.extra, swipe: m.extra.swipe_id, snap: m.extra.mvu }));
  const valid = () => current() && refs.every((ref, i) => {
    const m = messages[i];
    return m.id === ref.id && m.content === ref.content && !m.streaming && m.extra === ref.extra &&
      m.extra.swipe_id === ref.swipe && m.extra.mvu === ref.snap;
  });
  const latest_id = messages[messages.length - 1].id;
  const floors = messages.flatMap((m, index) => {
    if (m.role !== 'assistant' || m.id <= 0) return [];
    const snap = m.extra.mvu as (api.MvuSnapshot & { snapshot?: boolean }) | undefined;
    const saved = tree(snap?.stat_data);
    const pinned = snap?.snapshot === true;
    const line = m.content.slice(0, 240).replace(/<[^>]*>/g, ' ').replace(/\s+/g, ' ').trim().slice(0, 28);
    const label = [`第 ${index} 楼`, index === last ? '最近回复' : '', pinned ? '已保护' : '', line].filter(Boolean).join(' · ');
    return [{ index, label, saved, pinned }];
  });
  // 只读已保存的模型名，以免实际请求和界面展示的模型不同。
  const settings = action === 'retry' ? await api.getSettings() : null;
  const model = settings?.mvu_model || settings?.model || '';
  await openMvuDialog({
    action, floors, model, valid,
    async preview({ start, end, keep }, signal) {
      const check = () => {
        if (signal.aborted || !valid()) throw new Error(stale);
      };
      check();
      if (action === 'compact') {
        if (!Number.isSafeInteger(keep) || keep < 1 || keep > 1_000_000) throw new Error('请输入至少为 1 的整数。');
        const target = { character_id: cid, latest_id, keep };
        const info = await api.compactMvu(sid, { ...target, apply: false }, signal);
        check();
        if (!info.ok) throw new Error('暂时无法核对旧记录。');
        if (!info.count) return { description: '没有能安全缩小的旧记录，未作更改。' };
        return {
          description: `可整理 ${info.count} 条记录，变量数据预计减少 ${volume(info.bytes)}。`,
          async save() {
            check();
            const result = await api.compactMvu(sid, { ...target, apply: true });
            if (!result.ok) throw new Error('清理未完成，请重新打开会话核对。');
            return `已整理 ${result.count} 条记录，变量数据减少 ${volume(result.bytes)}。`;
          },
        };
      }
      const target = messages[end];
      if (target?.role !== 'assistant' || target.id <= 0 || (action === 'retry' && end !== last)) {
        throw new Error('请选择一条已有的角色回复。');
      }
      const address = { character_id: cid, message_id: target.id, content: target.content,
        swipe_id: typeof target.extra.swipe_id === 'number' ? target.extra.swipe_id : 0 };
      const old = target.extra.mvu as (api.MvuSnapshot & { snapshot?: boolean }) | undefined;
      const live = end === last && action !== 'pin';
      const expected = old?.stat_data ?? null;
      const original = live ? before.stat_data : expected ?? {};
      let next: MvuVars | undefined;
      if (action === 'pin') {
        if (!expected) throw new Error('该楼没有现成的变量快照。');
        if (old?.snapshot) return { description: '这一楼已受到保护。' };
      } else if (action === 'replay') {
        next = replayMvuRange(messages, start, end, initVarEntries);
      } else {
        const base = mvuRetryBase(messages, end, initVarEntries);
        const result = await api.previewMvuRetry(sid, { ...address, base: base.stat_data, model }, signal);
        check();
        if (!result.ok || !tree(result.stat_data) || !Object.keys(result.stat_data).length) {
          throw new Error('没有可用的变量结果，原进度已保留。');
        }
        const delta = computeDeltaData(base.stat_data, result.stat_data);
        const display = { ...base.display_data };
        deepMergeVars(display, delta);
        next = { ...base, stat_data: result.stat_data, display_data: display, delta_data: delta };
      }
      // 若最后一楼没存快照，当前进度仍可能包含用户在变量面板里修改的其他字段。
      if (next && live && Object.keys(original).length) {
        const prior = floors.filter(f => f.index < end && f.saved).at(-1);
        const reference = expected ?? (prior && (messages[prior.index].extra.mvu as api.MvuSnapshot).stat_data);
        if (reference && !jsonEqual(reference, original)) {
          const stat = mergeChanges(reference, next.stat_data, original, true);
          next = { ...next, stat_data: stat, delta_data: computeDeltaData(original, stat) };
        }
      }
      const changes = next ? summarize(original, next.stat_data) : [];
      if (next && !changes.length && expected && jsonEqual(unwrapStatTree(expected), unwrapStatTree(next.stat_data))) {
        return { description: '变量值没有变化，无需写入。' };
      }
      const description = action === 'pin' ? `将保留第 ${end} 楼的完整变量记录。`
        : (changes.length ? `${changes.length} 项变化。\n` : '可补回目标快照。\n') +
          (live ? '应用后更新当前进度，聊天正文保持原样。' : `只更新第 ${end} 楼的快照，后续楼层保持原样。`);
      return {
        description, changes,
        async save() {
          check();
          const snap = next ? { ...next, schema: { ...next.schema } } : undefined;
          const result = await api.applyManualMvu(sid, {
            ...address, operation: action, latest_id, expected, next: snap, live: live ? before.stat_data : undefined,
          });
          check();
          if (!result.ok || result.live !== live ||
              (next ? !jsonEqual(result.mvu?.stat_data, next.stat_data) : result.mvu?.snapshot !== true)) {
            throw new Error('无法确认保存结果，请重新打开对话核对。');
          }
          target.extra = { ...target.extra, mvu: result.mvu };
          if (next && live) {
            chat.mvuVariables = next;
            emitMvuEvent(MVU_EVENTS.VARIABLE_UPDATE_ENDED, next, before);
            broadcastMvuUpdate(next, before);
          }
          return action === 'pin' ? `已保护第 ${end} 楼的快照。` : `已更新第 ${end} 楼的变量。`;
        },
      };
    },
  });
}
