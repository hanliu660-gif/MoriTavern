// 聊天 store 的 MVU 变量树更新、脚本写回与截断回滚操作（自 stores/chat.ts 拆分，无环依赖）。
import type { Ref } from 'vue';
import * as api from '../api';
import { emitMvuEvent } from '../mvu/host';
import { applyMvuCommands, replayMvuVariables, withInitVarSeed } from '../mvu/mvuStore';
import type { MvuVars } from '../mvu/mvuStore';
import { parseUpdateVariable } from '../mvu/parser';
import { wrapStatTree } from '../mvu/unwrap';
import type { UiMessage } from '../sseReducer';
import { broadcastMvuUpdate } from '../utils/sandboxBroadcast';

export interface ChatMvuDeps {
  currentSessionId: Ref<string | null>;
  messages: Ref<UiMessage[]>;
  mvuVariables: Ref<MvuVars>;
  initVarEntries: Ref<Record<string, string>>;
}

export function createChatMvuOps(deps: ChatMvuDeps) {
  const { currentSessionId, messages, mvuVariables, initVarEntries } = deps;

  /** 消息完成时更新变量树并持久化快照(assistant 消息,解析 UpdateVariable) */
  async function applyMvuUpdate(m: { id: number; content: string; extra?: Record<string, unknown> }): Promise<void> {
    const parsed = parseUpdateVariable(m.content);
    if (parsed.commands.length === 0 && !parsed.initvar) return;
    // 先补世界书 [InitVar] 播种,再按序应用 _.set/JSONPatch 命令
    mvuVariables.value = applyMvuCommands(
      withInitVarSeed(mvuVariables.value, initVarEntries.value),
      parsed.commands,
      parsed.initvar,
    );
    // 对齐酒馆 Mvu.events.VARIABLE_UPDATE_ENDED('mag_variable_update_ended')
    emitMvuEvent('mag_variable_update_ended', {
      stat_data: mvuVariables.value.stat_data,
      display_data: mvuVariables.value.display_data,
    });
    // 广播给存活的角色卡脚本沙箱(wuwa 状态栏 eventOn 订阅随之重渲染)
    broadcastMvuUpdate(mvuVariables.value);
    // 持久化快照到该消息 extra.mvu
    if (currentSessionId.value && m.id > 0) {
      try {
        await api.saveMessageVariables(currentSessionId.value, m.id, {
          stat_data: mvuVariables.value.stat_data,
          display_data: mvuVariables.value.display_data,
        });
      } catch (e) {
        console.warn('保存变量快照失败', e);
      }
    }
  }

  /** 角色卡脚本主动写回变量树(整页卡/沙箱 `Mvu.replaceMvuData`) */
  async function replaceMvuVariables(next: { stat_data?: unknown; display_data?: unknown }): Promise<void> {
    const stat =
      next?.stat_data && typeof next.stat_data === 'object' && !Array.isArray(next.stat_data)
        ? next.stat_data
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
    const wrappedStat = wrapStatTree(stat, mvuVariables.value.stat_data) as Record<string, unknown>;
    const clonedDisp = JSON.parse(JSON.stringify(disp)) as Record<string, unknown>;
    mvuVariables.value = {
      stat_data: wrappedStat,
      display_data: clonedDisp,
    };
    emitMvuEvent('mag_variable_update_ended', {
      stat_data: mvuVariables.value.stat_data,
      display_data: mvuVariables.value.display_data,
    });
    broadcastMvuUpdate(mvuVariables.value);
    const sid = currentSessionId.value;
    const last = [...messages.value].reverse().find((m) => m.role === 'assistant' && m.id > 0);
    if (sid && last) {
      try {
        await api.saveMessageVariables(sid, last.id, {
          stat_data: mvuVariables.value.stat_data,
          display_data: mvuVariables.value.display_data,
        });
      } catch (e) {
        console.warn('保存变量快照失败', e);
      }
    }
  }

  /** 变量树回滚:取截断点前最近一条 assistant 消息的 extra.mvu 快照推回后端并重放 */
  async function rollbackMvuToMessages(sid: string, kept: UiMessage[], contextLabel: string): Promise<boolean> {
    try {
      let snap: api.MvuSnapshot | undefined;
      for (let i = kept.length - 1; i >= 0; i--) {
        const m = kept[i];
        if (m.role === 'assistant') {
          snap = (m.extra as { mvu?: api.MvuSnapshot } | undefined)?.mvu;
          if (snap?.stat_data) break;
        }
      }
      await api.saveAssistantVars(sid, snap?.stat_data ?? {});
      if (currentSessionId.value !== sid) return false;
      mvuVariables.value = withInitVarSeed(replayMvuVariables(kept), initVarEntries.value);
      broadcastMvuUpdate(mvuVariables.value);
    } catch (e) {
      console.warn(`回滚变量树失败(仅影响变量状态,不影响${contextLabel})`, e);
    }
    return true;
  }

  return { applyMvuUpdate, replaceMvuVariables, rollbackMvuToMessages };
}
