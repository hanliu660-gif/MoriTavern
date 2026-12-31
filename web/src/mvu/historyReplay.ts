import { applyInitVarContent } from './initvar';
import { applyMvuCommands, replayMvuVariables, withInitVarSeed, type MvuVars } from './mvuStore';
import { parseUpdateVariable } from './parser';
import { unwrapStatTree } from './unwrap';
import { emptyVariables, jsonEqual } from './variables';

type Message = { role: string; content: string; extra: Record<string, unknown> };

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function snapshot(msg: Message) {
  const snap = msg.extra.mvu;
  return msg.role === 'assistant' && object(snap) && object(snap.stat_data) ? snap.stat_data : undefined;
}

// 允许有正文依据的路径得到不同结果。其余路径若有单独写入的进度，不用重演结果覆盖。
function unrelatedChange(before: unknown, after: unknown, saved: unknown): boolean {
  if ((before === undefined || object(before)) && object(after) && object(saved)) {
    const original = before ?? {};
    const keys = new Set([...Object.keys(original), ...Object.keys(after), ...Object.keys(saved)]);
    for (const key of keys) {
      if (unrelatedChange(original[key], after[key], saved[key])) return true;
    }
    return false;
  }
  return jsonEqual(before, after) && !jsonEqual(after, saved);
}

function validateTarget(messages: Message[], end: number): void {
  if (!Number.isInteger(end) || messages[end]?.role !== 'assistant') {
    throw new Error('请选择有效的角色回复作为目标。');
  }
}

function replay(
  messages: Message[], start: number, end: number, initVars: Record<string, string>, retry: boolean,
): MvuVars {
  // 起点是完整快照，不能混入更早已被删除的键或再次执行起点的指令。
  let state = start === -1 ? emptyVariables() : replayMvuVariables([messages[start]]);
  let seed = start === -1;
  let hasUpdates = false;
  for (let i = start + 1; i <= end; i++) {
    const msg = messages[i];
    if (msg.role !== 'assistant') continue;
    const parsed = parseUpdateVariable(msg.content);
    const initial = seed ? parsed.initvar : undefined;
    if (initial && !applyInitVarContent(state, initial)) {
      throw new Error('无法读取开场初始变量，已保留原进度。');
    }
    if (seed) {
      state = withInitVarSeed(state, initVars);
      seed = false;
    }
    const before = state.stat_data;
    if (parsed.commands.length) {
      state = applyMvuCommands(state, parsed.commands, undefined, { requireComplete: true });
      hasUpdates = true;
    } else if (initial) {
      hasUpdates = true;
    } else if (parsed.cleaned !== msg.content) {
      throw new Error('发现无法重演的变量指令，已保留原进度。');
    } else if (i === end) {
      state.delta_data = {};
    }
    // 重试会重新生成目标的额外解析，因此不读取它原来的结果。
    const stored = retry && i === end ? undefined : snapshot(msg);
    if (stored && unrelatedChange(unwrapStatTree(before), unwrapStatTree(state.stat_data), unwrapStatTree(stored))) {
      throw new Error('快照含有无法从正文恢复的变化，请从该条或之后的快照开始。');
    }
  }
  if (!retry && !hasUpdates) throw new Error('所选区间没有可重演的变量指令。');
  if (retry && !Object.keys(state.stat_data).length) throw new Error('缺少可用于重新解析的起始变量。');
  return state;
}

/** 起点和目标均为当前消息列表的下标。-1 表示从开场前初始化。返回单个目标快照。 */
export function replayMvuRange(
  messages: Message[], start: number, end: number, initVars: Record<string, string>,
): MvuVars {
  validateTarget(messages, end);
  if (!Number.isInteger(start) || start < -1 || start >= end || (start >= 0 && !snapshot(messages[start]))) {
    throw new Error('请选择目标之前有变量快照的角色回复，或从开场前开始。');
  }
  return replay(messages, start, end, initVars, false);
}

/** 从最近完整状态补放后续正文指令，再交给额外模型。不会把目标旧结果作为新起点。 */
export function mvuRetryBase(messages: Message[], end: number, initVars: Record<string, string>): MvuVars {
  validateTarget(messages, end);
  let start = end - 1;
  while (start >= 0 && !snapshot(messages[start])) start--;
  return replay(messages, start, end, initVars, true);
}
