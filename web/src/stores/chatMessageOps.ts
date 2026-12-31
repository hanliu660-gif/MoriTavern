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
  chatRevision?: Ref<number>;
  chatUnavailable?: Ref<boolean>;
  messages: Ref<UiMessage[]>;
  generating: Ref<boolean>;
  mvuVariables: Ref<MvuVars>;
  initVarEntries: Ref<Record<string, string>>;
  isTimelineLocked: () => boolean;
  setTimelineLocked: (locked: boolean) => void;
  loadHistory: (sessionId: string, strict?: boolean) => Promise<void>;
  loadSessions: (characterId: string) => Promise<void>;
  switchSession: (id: string) => Promise<void>;
  updateContextTokens: (msgs: Array<{ role: string; content: string }>) => Promise<void>;
  rollbackMvuToMessages: (sid: string, kept: UiMessage[], contextLabel: string) => Promise<boolean>;
  startStream: (text: string, opts?: StartStreamOptions) => Promise<api.SendOutcome>;
}

export function createChatMessageOps(deps: ChatMessageOpsDeps) {
  const {
    currentSessionId,
    chatRevision,
    chatUnavailable,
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

  function active(sid: string, revision?: number) {
    return currentSessionId.value === sid && chatRevision?.value === revision && !chatUnavailable?.value;
  }

  /** 中间楼层在新分支重发。原线不改写，末尾重试也不调用截断接口。 */
  async function resendMessage(id: number, newText?: string): Promise<void> {
    let sid = currentSessionId.value;
    if (!sid || generating.value || isTimelineLocked() || id <= 0) return;
    if (newText !== undefined && !newText.trim()) throw new Error('重发内容不能为空');
    let revision = chatRevision?.value;
    setTimelineLocked(true);
    try {
      await loadHistory(sid, true);
      if (!active(sid, revision)) return;
      const index = messages.value.findIndex((m) => m.id === id && m.role === 'user');
      if (index < 0) throw new Error('原消息已变化，请刷新后重试');
      let anchor = messages.value[index];
      if (index < messages.value.length - 1) {
        const cid = currentCharacterIdValue();
        if (!cid) throw new Error('无法确定当前角色，未重发');
        const fork = await api.forkSession(sid, { upto_message_id: id });
        if (currentCharacterIdValue() !== cid || !active(sid, revision)) return;
        await loadSessions(cid);
        if (currentCharacterIdValue() !== cid || !active(sid, revision)) return;
        if (fork.session.id === sid || fork.session.character_id !== cid) throw new Error('分支信息无效');
        sid = fork.session.id;
        // 切入新分支会同步更换选择并重置旧锁。只为本次切换接续写锁。
        const switching = switchSession(sid);
        revision = chatRevision?.value;
        setTimelineLocked(true);
        await switching;
        if (currentCharacterIdValue() !== cid || !active(sid, revision)) return;
        const tail = messages.value.at(-1);
        if (!tail || tail.role !== 'user' || tail.id <= 0 || tail.id === id
            || !('session_id' in tail) || tail.session_id !== sid || messages.value.length !== fork.message_count) {
          throw new Error('分支消息未正确加载，已停止重发，原会话仍保留');
        }
        anchor = tail;
      }
      const anchorId = anchor.id;
      if (newText !== undefined) {
        const updated = await api.updateMessage(sid, anchorId, newText);
        if (!active(sid, revision)) return;
        const current = messages.value.at(-1);
        if (!current || current.id !== anchorId) throw new Error('消息已变化，请刷新后重试');
        current.content = updated.content;
        current.extra = updated.extra;
        delete current.content_display;
      }
      const text = messages.value.at(-1)?.content;
      if (!text?.trim()) return;
      if (!(await rollbackMvuToMessages(sid, messages.value, '重发'))) return;
      if (!active(sid, revision)) return;
      await startStream(text, { resendMessageId: anchorId });
    } finally {
      if (revision === chatRevision?.value) setTimelineLocked(false);
    }
  }

  /**
   * 生成新版本(阶段六 6f):对该 assistant 消息重新生成。
   * 原消息保留在后端(引擎收尾原地更新该行,旧内容并入 extra.swipes,id 稳定)。
   */
  async function regenerateMessage(id: number): Promise<void> {
    const sid = currentSessionId.value;
    if (!sid || generating.value || isTimelineLocked()) return;
    const revision = chatRevision?.value;
    setTimelineLocked(true);
    try {
      await loadHistory(sid);
      if (!active(sid, revision)) return;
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
      // 先核对前置输入。开场白没有可重放的请求，不能截断后文。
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
      if (idx !== messages.value.length - 1) {
        await api.truncateMessages(sid, id);
        if (!active(sid, revision)) return;
        messages.value = messages.value.slice(0, idx + 1);
      }
      const kept = messages.value.slice(0, idx);
      if (!(await rollbackMvuToMessages(sid, kept, '重生成')) || !active(sid, revision)) return;
      const prevMsg = { ...msg, extra: { ...msg.extra }, streaming: false };
      const nextExtra: Record<string, unknown> = { ...msg.extra };
      delete nextExtra.truncated;
      delete nextExtra.interrupted;
      delete nextExtra.status_bar;
      delete nextExtra.thinking;
      messages.value[idx] = { id: msg.id, role: msg.role, content: '', reasoning: '', extra: nextExtra, streaming: true };
      const outcome = await startStream(userText, { regenerateAssistantId: id });
      if (!outcome.accepted && active(sid, revision)) {
        const curIdx = messages.value.findIndex((m) => m.id === id);
        if (curIdx >= 0 && !messages.value[curIdx].content.trim()) {
          messages.value[curIdx] = prevMsg;
        }
      }
    } finally {
      if (revision === chatRevision?.value) setTimelineLocked(false);
    }
  }

  /**
   * 继续生成(Phase 3 Continue):原地衔接末条 assistant 消息末尾继续流式输出,
   * 保留原文内容与已有思考过程,仅清除 truncated/interrupted 标记。
   */
  async function continueMessage(id: number): Promise<void> {
    const sid = currentSessionId.value;
    if (!sid || generating.value || isTimelineLocked()) return;
    const revision = chatRevision?.value;
    setTimelineLocked(true);
    try {
      await loadHistory(sid);
      if (!active(sid, revision)) return;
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
      if (revision === chatRevision?.value) setTimelineLocked(false);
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
    const revision = chatRevision?.value;
    setTimelineLocked(true);
    try {
      const res = await api.forkSession(sid, {
        ...(uptoMessageId !== undefined ? { upto_message_id: uptoMessageId } : {}),
        ...(title?.trim() ? { title: title.trim() } : {}),
      });
      if (currentCharacterIdValue() !== cid || !active(sid, revision)) return res.session;
      if (!res.session.id || res.session.id === sid || res.session.character_id !== cid) throw new Error('分支信息无效');
      await loadSessions(cid);
      if (currentCharacterIdValue() !== cid || !active(sid, revision)) return res.session;
      await switchSession(res.session.id);
      return res.session;
    } finally {
      if (revision === chatRevision?.value) setTimelineLocked(false);
    }
  }

  /** 切换消息 swipe 版本(阶段六 6f):调后端切换 content 列并写入 extra.swipe_id */
  async function swipeMessage(id: number, swipeId: number): Promise<void> {
    const sid = currentSessionId.value;
    if (!sid || generating.value || isTimelineLocked()) return;
    const revision = chatRevision?.value;
    setTimelineLocked(true);
    try {
      const res = await api.swipeMessage(sid, id, swipeId);
      if (!active(sid, revision)) return;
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
      if (revision === chatRevision?.value) setTimelineLocked(false);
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
