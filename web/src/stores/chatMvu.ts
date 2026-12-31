// 聊天 store 的 MVU 变量树更新、脚本写回、编辑重算与截断回滚操作（自 stores/chat.ts 拆分，无环依赖）。
import type { Ref } from 'vue';
import * as api from '../api';
import { emitMvuEvent, MVU_EVENTS } from '../mvu/host';
import { applyInitVarContent } from '../mvu/initvar';
import { applyMvuCommands, deepMergeVars, replayMvuVariables, withInitVarSeed } from '../mvu/mvuStore';
import type { MvuVars } from '../mvu/mvuStore';
import { hasUpdateVariable, parseUpdateVariable } from '../mvu/parser';
import { enforceMvuSchemasOnVars, validateAndCoerceStatData, type MvuObjectSchemaNode } from '../mvu/schema';
import { unwrapStatTree, wrapStatTree } from '../mvu/unwrap';
import { computeDeltaData, emptyVariables } from '../mvu/variables';
import type { UiMessage } from '../sseReducer';
import { broadcastMvuUpdate } from '../utils/sandboxBroadcast';

export interface ChatMvuDeps {
  currentSessionId: Ref<string | null>;
  chatRevision?: Ref<number>;
  chatUnavailable?: Ref<boolean>;
  messages: Ref<UiMessage[]>;
  mvuVariables: Ref<MvuVars>;
  initVarEntries: Ref<Record<string, string>>;
}

function cloneMvuVars(v: MvuVars): MvuVars {
  try {
    return JSON.parse(JSON.stringify(v)) as MvuVars;
  } catch {
    return emptyVariables();
  }
}

function toSnapshotPayload(v: MvuVars): api.MvuSnapshot {
  const schemaObj = v.schema ?? { type: 'object', properties: {} };
  return {
    stat_data: v.stat_data,
    display_data: v.display_data,
    delta_data: v.delta_data ?? {},
    schema: { ...schemaObj },
    initialized_lorebooks: v.initialized_lorebooks ?? {},
  };
}

export function createChatMvuOps(deps: ChatMvuDeps) {
  const { currentSessionId, chatRevision, chatUnavailable, messages, mvuVariables, initVarEntries } = deps;

  function active(sid: string, revision?: number): boolean {
    return currentSessionId.value === sid && chatRevision?.value === revision && !chatUnavailable?.value;
  }

  /** 消息完成时更新变量树、派发完整 MVU 生命周期事件并持久化快照 */
  async function applyMvuUpdate(m: { id: number; content: string; extra?: Record<string, unknown> }): Promise<void> {
    const parsed = parseUpdateVariable(m.content);
    if (parsed.commands.length === 0 && !parsed.initvar) return;
    const prevRaw = mvuVariables.value;
    const hadData = Object.keys(prevRaw.stat_data ?? {}).length > 0;
    // 先补世界书 [InitVar] 播种,再按序应用 _.set/JSONPatch 命令
    const seeded = withInitVarSeed(prevRaw, initVarEntries.value);
    const before = cloneMvuVars(seeded);
    if (!hadData && Object.keys(seeded.stat_data).length > 0) {
      emitMvuEvent(MVU_EVENTS.VARIABLE_INITIALIZED, seeded, 0);
    }
    emitMvuEvent(MVU_EVENTS.VARIABLE_UPDATE_STARTED, seeded, false);
    emitMvuEvent(MVU_EVENTS.COMMAND_PARSED, seeded, parsed.commands, m.content);

    const next = applyMvuCommands(seeded, parsed.commands, parsed.initvar, {
      onVariableUpdated: (statData, path, oldVal, newVal) => {
        emitMvuEvent(MVU_EVENTS.SINGLE_VARIABLE_UPDATED, statData, path, oldVal, newVal);
      },
    });
    const swipeId = typeof m.extra?.swipe_id === 'number' ? m.extra.swipe_id : 0;
    emitMvuEvent(MVU_EVENTS.BEFORE_MESSAGE_UPDATE, {
      variables: next,
      message_id: m.id,
      swipe_id: swipeId,
      message_content: m.content,
    });
    mvuVariables.value = next;

    const snap = toSnapshotPayload(next);
    const targetMsg = messages.value.find((item) => item.id === m.id);
    if (targetMsg) {
      targetMsg.extra = { ...(targetMsg.extra ?? {}), mvu: snap };
    }
    // 2 参 VARIABLE_UPDATE_ENDED(variables, before)
    emitMvuEvent(MVU_EVENTS.VARIABLE_UPDATE_ENDED, next, before);
    broadcastMvuUpdate(next, before);

    if (currentSessionId.value && m.id > 0 && typeof api.saveMessageVariables === 'function') {
      try {
        await api.saveMessageVariables(currentSessionId.value, m.id, snap);
      } catch (e) {
        console.warn('保存变量快照失败', e);
      }
    }
  }

  /**
   * 编辑消息后立即重算 MVU 变量树并广播：
   * - 对被编辑的 assistant 消息重新解析 `<UpdateVariable>` / `<VariableUpdate>` / `<Update>`（忽略旧 extra.mvu 缓存）；
   * - 按序重放其后消息并刷新消息快照、派发 2 参 VARIABLE_UPDATE_ENDED、广播至全部存活沙箱并异步持久化。
   */
  async function recalculateMvuAfterEdit(sid: string, editedIdx: number): Promise<void> {
    const before = cloneMvuVars(mvuVariables.value);
    const revision = chatRevision?.value;
    const edited = messages.value[editedIdx];
    if (!edited || edited.role !== 'assistant') {
      const replayed = withInitVarSeed(replayMvuVariables(messages.value), initVarEntries.value);
      mvuVariables.value = replayed;
      emitMvuEvent(MVU_EVENTS.VARIABLE_UPDATE_ENDED, replayed, before);
      broadcastMvuUpdate(replayed, before);
      return;
    }

    let state = withInitVarSeed(replayMvuVariables(messages.value.slice(0, editedIdx)), initVarEntries.value);
    const parsed = parseUpdateVariable(edited.content);
    emitMvuEvent(MVU_EVENTS.VARIABLE_UPDATE_STARTED, state, false);
    emitMvuEvent(MVU_EVENTS.COMMAND_PARSED, state, parsed.commands, edited.content);

    const onVar = (statData: Record<string, unknown>, path: string, oldVal: unknown, newVal: unknown): void => {
      emitMvuEvent(MVU_EVENTS.SINGLE_VARIABLE_UPDATED, statData, path, oldVal, newVal);
    };

    if (parsed.initvar || parsed.commands.length > 0) {
      if (editedIdx === 0 && parsed.initvar) {
        const fresh = emptyVariables();
        applyInitVarContent(fresh, parsed.initvar);
        const seededFloor0 = withInitVarSeed(fresh, initVarEntries.value);
        state = applyMvuCommands(seededFloor0, parsed.commands, undefined, { onVariableUpdated: onVar });
      } else {
        state = applyMvuCommands(state, parsed.commands, parsed.initvar, { onVariableUpdated: onVar });
      }
    } else {
      state = {
        ...state,
        delta_data: computeDeltaData(before.stat_data, state.stat_data, state.display_data),
      };
    }

    const editedSnap = toSnapshotPayload(state);
    edited.extra = { ...(edited.extra ?? {}), mvu: editedSnap };

    // 重放被编辑楼层之后的 assistant 消息
    for (let i = editedIdx + 1; i < messages.value.length; i += 1) {
      const m = messages.value[i];
      if (m.role !== 'assistant') continue;
      if (m.content && (hasUpdateVariable(m.content) || m.content.includes('<initvar>'))) {
        const sub = parseUpdateVariable(m.content);
        if (sub.commands.length > 0 || sub.initvar) {
          state = applyMvuCommands(state, sub.commands, sub.initvar);
          m.extra = { ...(m.extra ?? {}), mvu: toSnapshotPayload(state) };
          continue;
        }
      }
      const snap = (m.extra as { mvu?: api.MvuSnapshot } | undefined)?.mvu;
      if (snap?.stat_data) {
        const prevStat = JSON.parse(JSON.stringify(state.stat_data)) as Record<string, unknown>;
        deepMergeVars(state.stat_data, snap.stat_data);
        deepMergeVars(state.display_data, snap.display_data ?? snap.stat_data);
        state.delta_data = computeDeltaData(prevStat, state.stat_data, state.display_data);
      }
    }

    emitMvuEvent(MVU_EVENTS.BEFORE_MESSAGE_UPDATE, {
      variables: state,
      message_id: edited.id,
      swipe_id: typeof edited.extra?.swipe_id === 'number' ? edited.extra.swipe_id : 0,
      message_content: edited.content,
    });
    mvuVariables.value = state;
    emitMvuEvent(MVU_EVENTS.VARIABLE_UPDATE_ENDED, state, before);
    broadcastMvuUpdate(state, before);

    if (!active(sid, revision)) return;
    if (edited.id > 0 && typeof api.saveMessageVariables === 'function') {
      try {
        await api.saveMessageVariables(sid, edited.id, editedSnap);
      } catch (e) {
        console.warn('保存编辑后的变量快照失败', e);
      }
    }
    if (active(sid, revision) && typeof api.saveAssistantVars === 'function') {
      try {
        await api.saveAssistantVars(sid, state.stat_data);
      } catch (e) {
        console.warn('同步编辑后的会话变量树失败', e);
      }
    }
  }

  /** 角色卡脚本主动写回变量树(整页卡/沙箱 `Mvu.replaceMvuData`) */
  async function replaceMvuVariables(next: {
    stat_data?: unknown;
    display_data?: unknown;
    delta_data?: unknown;
    schema?: unknown;
    initialized_lorebooks?: unknown;
  }): Promise<void> {
    if (chatUnavailable?.value) return;
    const stat =
      next?.stat_data && typeof next.stat_data === 'object' && !Array.isArray(next.stat_data)
        ? (next.stat_data as Record<string, unknown>)
        : {};
    const disp =
      next?.display_data && typeof next.display_data === 'object' && !Array.isArray(next.display_data)
        ? next.display_data
        : stat;
    let size: number;
    try {
      size = JSON.stringify({ stat_data: stat, display_data: disp }).length;
    } catch {
      console.warn('角色卡脚本写回的变量无法序列化,已忽略');
      return;
    }
    if (size > 512 * 1024) {
      console.warn(`角色卡脚本写回的变量过大(${Math.round(size / 1024)}KB),已忽略`);
      return;
    }
    const before = cloneMvuVars(mvuVariables.value);
    const prevBare = unwrapStatTree(before.stat_data) as Record<string, unknown>;
    const schema =
      next?.schema && typeof next.schema === 'object' && !Array.isArray(next.schema)
        ? (next.schema as MvuObjectSchemaNode)
        : before.schema;
    const coercedStat = validateAndCoerceStatData(stat, prevBare, schema);
    const wrappedStat = wrapStatTree(coercedStat, mvuVariables.value.stat_data) as Record<string, unknown>;
    const clonedDisp = JSON.parse(JSON.stringify(disp)) as Record<string, unknown>;
    const delta =
      next?.delta_data && typeof next.delta_data === 'object' && !Array.isArray(next.delta_data) && Object.keys(next.delta_data as Record<string, unknown>).length > 0
        ? (JSON.parse(JSON.stringify(next.delta_data)) as Record<string, unknown>)
        : computeDeltaData(before.stat_data, wrappedStat, clonedDisp);
    const books =
      next?.initialized_lorebooks && typeof next.initialized_lorebooks === 'object' && !Array.isArray(next.initialized_lorebooks)
        ? (JSON.parse(JSON.stringify(next.initialized_lorebooks)) as Record<string, unknown[]>)
        : (before.initialized_lorebooks ?? {});

    const updated: MvuVars = {
      stat_data: wrappedStat,
      display_data: clonedDisp,
      delta_data: delta,
      schema: schema ?? { type: 'object', properties: {} },
      initialized_lorebooks: books,
    };
    enforceMvuSchemasOnVars(updated, before);
    mvuVariables.value = updated;
    emitMvuEvent(MVU_EVENTS.VARIABLE_UPDATE_ENDED, updated, before);
    broadcastMvuUpdate(updated, before);

    const sid = currentSessionId.value;
    const last = [...messages.value].reverse().find((m) => m.role === 'assistant' && m.id > 0);
    if (sid && last && typeof api.saveMessageVariables === 'function') {
      try {
        await api.saveMessageVariables(sid, last.id, toSnapshotPayload(updated));
      } catch (e) {
        console.warn('保存变量快照失败', e);
      }
    }
  }

  /** 变量树回滚:取截断点前最近一条 assistant 消息的 extra.mvu 快照推回后端并重放 */
  async function rollbackMvuToMessages(sid: string, kept: UiMessage[], contextLabel: string): Promise<boolean> {
    const revision = chatRevision?.value;
    if (!active(sid, revision)) return false;
    try {
      const before = cloneMvuVars(mvuVariables.value);
      let snap: api.MvuSnapshot | undefined;
      for (let i = kept.length - 1; i >= 0; i--) {
        const m = kept[i];
        if (m.role === 'assistant') {
          snap = (m.extra as { mvu?: api.MvuSnapshot } | undefined)?.mvu;
          if (snap?.stat_data) break;
        }
      }
      await api.saveAssistantVars(sid, snap?.stat_data ?? {});
      if (!active(sid, revision)) return false;
      mvuVariables.value = withInitVarSeed(replayMvuVariables(kept), initVarEntries.value);
      broadcastMvuUpdate(mvuVariables.value, before);
    } catch (e) {
      console.warn(`回滚变量树失败(仅影响变量状态,不影响${contextLabel})`, e);
    }
    return active(sid, revision);
  }

  return { applyMvuUpdate, recalculateMvuAfterEdit, replaceMvuVariables, rollbackMvuToMessages };
}
