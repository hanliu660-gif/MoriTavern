// 聊天 store 的消息时间线操作（重发/重生成/续写/分支/swipe 切换；自 stores/chat.ts 拆分）。
import type { Ref } from 'vue';
import * as api from '../api';
import { replayMvuVariables, withInitVarSeed } from '../mvu/mvuStore';
import type { MvuVars } from '../mvu/mvuStore';
import type { UiMessage } from '../sseReducer';
import { broadcastCardEvent, broadcastMvuUpdate } from '../utils/sandboxBroadcast';
import { currentCharacterIdValue } from './storeBridge';

export interface StartStreamOptions {
  resendMessageId?: number;
  regenerateAssistantId?: number;
  continueAssistantId?: number;
  attachments?: api.ChatAttachment[];
}

export interface ChatMessageOpsDeps {
  currentSessionId: Ref<string | null>;
  messages: Ref<UiMessage[]>;
  generating: Ref<boolean>;
  mvuVariables: Ref<MvuVars>;
  initVarEntries: Ref<Record<string, string>>;
  isTimelineLocked: () => boolean;
  setTimelineLocked: (locked: boolean) => void;
  loadHistory: (sessionId: string) => Promise<void>;
  loadSessions: (characterId: string) => Promise<void>;
  switchSession: (id: string) => Promise<void>;
  updateContextTokens: (msgs: Array<{ role: string; content: string }>) => Promise<void>;
  rollbackMvuToMessages: (sid: string, kept: UiMessage[], contextLabel: string) => Promise<boolean>;
  startStream: (text: string, opts?: StartStreamOptions) => Promise<api.SendOutcome>;
}

export function createChatMessageOps(deps: ChatMessageOpsDeps) {
  const {
    currentSessionId,
    messages,
    generating,
    mvuVariables,
    initVarEntries,
    isTimelineLocked,
    setTimelineLocked,
    loadHistory,
    loadSessions,
    switchSession,
    updateContextTokens,
    rollbackMvuToMessages,
    startStream,
  } = deps;

  /**
   * 重发指定 user 消息:可同时替换为 newText,丢弃该消息之后的所有历史并重新生成。
   * 不再把用户消息重复插入数据库,仅更新内容并截断后续。
   */
  async function resendMessage(id: number, newText?: string): Promise<void> {
    const sid = currentSessionId.value;
    if (!sid || generating.value || isTimelineLocked()) return;
    setTimelineLocked(true);
    try {
      await loadHistory(sid);
      if (currentSessionId.value !== sid) return;
      const msg = messages.value.find((m) => m.id === id);
      if (!msg) {
        console.warn('重发目标消息不存在(刷新历史后仍未找到),已中止');
        return;
      }
      const anchorId = msg.id;
      if (anchorId <= 0) {
        console.warn('重发目标消息尚未落库,请稍后重试');
        return;
      }

      if (newText !== undefined && newText !== null && newText.trim() !== '') {
        const updated = await api.updateMessage(sid, anchorId, newText);
        if (currentSessionId.value !== sid) return;
        const idx = messages.value.findIndex((m) => m.id === anchorId);
        if (idx >= 0) {
          messages.value[idx].content = updated.content;
          messages.value[idx].extra = updated.extra;
          delete messages.value[idx].content_display;
        }
      }

      const idx = messages.value.findIndex((m) => m.id === anchorId);
      if (idx < 0) return;
      const text = messages.value[idx].content;
      if (!text.trim()) return;

      await api.truncateMessages(sid, anchorId);
      if (currentSessionId.value !== sid) return;
      const kept = messages.value.slice(0, idx + 1);
      if (!(await rollbackMvuToMessages(sid, kept, '重发'))) return;
      messages.value = kept;
      await startStream(text, { resendMessageId: anchorId });
    } finally {
      setTimelineLocked(false);
    }
  }

  /**
   * 生成新版本(阶段六 6f):对该 assistant 消息重新生成。
   * 原消息保留在后端(引擎收尾原地更新该行,旧内容并入 extra.swipes,id 稳定)。
   */
  async function regenerateMessage(id: number): Promise<void> {
    const sid = currentSessionId.value;
    if (!sid || generating.value || isTimelineLocked()) return;
    setTimelineLocked(true);
    try {
      await loadHistory(sid);
      if (currentSessionId.value !== sid) return;
      const idx = messages.value.findIndex((m) => m.id === id);
      if (idx < 0) {
        console.warn('重生成目标消息不存在(刷新历史后仍未找到),已中止');
        return;
      }
      const msg = messages.value[idx];
      if (msg.role !== 'assistant' || id <= 0) {
        console.warn('重生成目标消息尚未落库或不是 assistant 消息,已中止');
        return;
      }
      if (idx !== messages.value.length - 1) {
        await api.truncateMessages(sid, id);
        if (currentSessionId.value !== sid) return;
        messages.value = messages.value.slice(0, idx + 1);
      }
      let userText = '';
      for (let i = idx - 1; i >= 0; i--) {
        const m = messages.value[i];
        if (m.role === 'user') {
          userText = m.content;
          break;
        }
      }
      if (!userText.trim()) {
        console.warn('重生成目标消息前没有可用的用户消息,已中止');
        return;
      }
      const kept = messages.value.slice(0, idx);
      if (!(await rollbackMvuToMessages(sid, kept, '重生成'))) return;
      const prevMsg = { ...msg, extra: { ...msg.extra }, streaming: false };
      const nextExtra: Record<string, unknown> = { ...msg.extra };
      delete nextExtra.truncated;
      delete nextExtra.interrupted;
      delete nextExtra.status_bar;
      delete nextExtra.thinking;
      messages.value[idx] = { id: msg.id, role: msg.role, content: '', reasoning: '', extra: nextExtra, streaming: true };
      const outcome = await startStream(userText, { regenerateAssistantId: id });
      if (!outcome.accepted && currentSessionId.value === sid) {
        const curIdx = messages.value.findIndex((m) => m.id === id);
        if (curIdx >= 0 && !messages.value[curIdx].content.trim()) {
          messages.value[curIdx] = prevMsg;
        }
      }
    } finally {
      setTimelineLocked(false);
    }
  }

  /**
   * 继续生成(Phase 3 Continue):原地衔接末条 assistant 消息末尾继续流式输出,
   * 保留原文内容与已有思考过程,仅清除 truncated/interrupted 标记。
   */
  async function continueMessage(id: number): Promise<void> {
    const sid = currentSessionId.value;
    if (!sid || generating.value || isTimelineLocked()) return;
    setTimelineLocked(true);
    try {
      await loadHistory(sid);
      if (currentSessionId.value !== sid) return;
      const idx = messages.value.findIndex((m) => m.id === id);
      if (idx < 0 || idx !== messages.value.length - 1) return;
      const msg = messages.value[idx];
      if (msg.role !== 'assistant' || id <= 0) return;
      const nextExtra: Record<string, unknown> = { ...msg.extra };
      delete nextExtra.truncated;
      delete nextExtra.interrupted;
      const prevThinking = typeof nextExtra.thinking === 'string' ? nextExtra.thinking : '';
      messages.value[idx] = {
        id: msg.id,
        role: msg.role,
        content: msg.content,
        reasoning: prevThinking,
        extra: nextExtra,
        streaming: true,
      };
      await startStream('', { continueAssistantId: id });
    } finally {
      setTimelineLocked(false);
    }
  }

  /** 分支会话(Phase 3 Fork):从指定楼层(或当前末尾)复制历史/摘要/变量快照新建分支并立即切入 */
  async function forkFromMessage(
    uptoMessageId?: number,
    title?: string,
  ): Promise<api.SessionInfo | null> {
    const sid = currentSessionId.value;
    const cid = currentCharacterIdValue();
    if (!sid || !cid || generating.value || isTimelineLocked()) return null;
    setTimelineLocked(true);
    try {
      const res = await api.forkSession(sid, {
        ...(uptoMessageId !== undefined ? { upto_message_id: uptoMessageId } : {}),
        ...(title?.trim() ? { title: title.trim() } : {}),
      });
      if (currentCharacterIdValue() !== cid) return res.session;
      await loadSessions(cid);
      await switchSession(res.session.id);
      return res.session;
    } finally {
      setTimelineLocked(false);
    }
  }

  /** 切换消息 swipe 版本(阶段六 6f):调后端切换 content 列并写入 extra.swipe_id */
  async function swipeMessage(id: number, swipeId: number): Promise<void> {
    const sid = currentSessionId.value;
    if (!sid || generating.value || isTimelineLocked()) return;
    setTimelineLocked(true);
    try {
      const res = await api.swipeMessage(sid, id, swipeId);
      if (currentSessionId.value !== sid) return;
      const idx = messages.value.findIndex((m) => m.id === id);
      if (idx >= 0) {
        const m = messages.value[idx];
        const resExtra = (res as { extra?: Record<string, unknown> }).extra;
        const mergedExtra = resExtra
          ? { ...m.extra, ...resExtra, swipe_id: res.swipe_id }
          : { ...m.extra, swipe_id: res.swipe_id };
        messages.value[idx] = { id: m.id, role: m.role, content: res.content, extra: mergedExtra, streaming: false };
        updateContextTokens(messages.value);
        mvuVariables.value = withInitVarSeed(replayMvuVariables(messages.value), initVarEntries.value);
        broadcastMvuUpdate(mvuVariables.value);
        broadcastCardEvent('message_swiped', idx);
      }
    } catch (e) {
      console.warn('切换 swipe 版本失败', e);
    } finally {
      setTimelineLocked(false);
    }
  }

  return {
    resendMessage,
    regenerateMessage,
    continueMessage,
    forkFromMessage,
    swipeMessage,
  };
}
