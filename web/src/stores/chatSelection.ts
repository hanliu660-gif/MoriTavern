// 选择和读取分开计数。同一会话可能先后打开两次，也可能在同一次选择里刷新两次。
import { computed, ref } from 'vue';
import * as api from '../api';
import { showToast } from '../composables/useFeedback';
import { writeLastSessionId } from '../lastPosition';
import { broadcastCardEvent } from '../utils/sandboxBroadcast';
import { useComposerDraftsStore } from './composerDrafts';
import { currentCharacterIdValue } from './storeBridge';
import { useUiPrefsStore } from './uiPrefs';

type History = Awaited<ReturnType<typeof api.fetchHistory>>;
type Failure = 'sessions' | 'history';
type Created = { revision: number; id: string; characterId: string };

export function createChatSelection(deps: {
  reset: () => void;
  apply: (history: History) => void;
  generating: () => boolean;
  hasMessages: () => boolean;
}) {
  const currentSessionId = ref<string | null>(null);
  const sessions = ref<api.SessionInfo[]>([]);
  const chatRevision = ref(0);
  const loadingHistory = ref(false);
  const chatLoadFailure = ref<Failure | null>(null);
  const chatUnavailable = computed(() => loadingHistory.value || chatLoadFailure.value !== null);
  let historyRequest = 0;
  let selectionRequest = 0;
  let listRequest = 0;
  let creating = false;
  let notice = '';

  function clearFailure() {
    chatLoadFailure.value = null;
    const prefs = useUiPrefsStore();
    if (notice && prefs.dataLoadError === notice) prefs.dataLoadError = null;
    notice = '';
  }

  function fail(kind: Failure, message: string) {
    chatLoadFailure.value = kind;
    notice = message;
    useUiPrefsStore().dataLoadError = notice;
  }

  // 必须在修改角色 ID 和任何 await 之前作废旧流并同步撤下正文。
  function moveTo(id: string | null, loading = false) {
    ++selectionRequest;
    ++historyRequest;
    ++listRequest;
    ++chatRevision.value;
    creating = false;
    loadingHistory.value = loading;
    deps.reset();
    currentSessionId.value = id;
    clearFailure();
    return chatRevision.value;
  }

  function beginCharacterSelection(loading = true) {
    const revision = moveTo(null, loading);
    sessions.value = [];
    return revision;
  }

  function finishCharacterSelection(revision: number, error?: string) {
    if (chatRevision.value !== revision) return;
    if (error) fail('sessions', error);
    loadingHistory.value = false;
  }

  async function loadSessions(characterId: string): Promise<void> {
    const request = ++listRequest;
    const list = await api.listSessions(characterId);
    if (request !== listRequest || currentCharacterIdValue() !== characterId) return;
    if (list.some(item => item.character_id && item.character_id !== characterId)) {
      throw new Error('会话列表与所选角色不一致');
    }
    sessions.value = list;
  }

  async function loadHistory(id: string, strict = false): Promise<void> {
    if (!id || creating || currentSessionId.value !== id) return;
    const request = ++historyRequest;
    const cid = currentCharacterIdValue();
    const active = () => request === historyRequest && currentSessionId.value === id && currentCharacterIdValue() === cid;
    loadingHistory.value = true;
    try {
      const history = await api.fetchHistory(id);
      if (!active()) return;
      if (history.some(line => line.session_id && line.session_id !== id)) {
        throw new Error('会话与返回的消息不一致，请重试');
      }
      deps.apply(history);
      clearFailure();
    } catch (error) {
      if (!active()) return;
      fail('history', `加载聊天记录失败:${(error as Error)?.message ?? error}`);
      if (strict) throw error;
    } finally {
      if (request === historyRequest) loadingHistory.value = false;
    }
  }

  async function switchSession(id: string): Promise<void> {
    if (!id || deps.generating()) return;
    const cid = currentCharacterIdValue();
    if (!cid) return;
    const listed = sessions.value.find(s => s.id === id);
    if (listed?.character_id && listed.character_id !== cid) return;
    if (!listed) {
      // 画廊、同步或分支入口可能比本地会话列表更新。历史接口不含所属角色，必须先核对。
      const request = ++selectionRequest;
      const active = () => request === selectionRequest && currentCharacterIdValue() === cid && !deps.generating();
      try {
        const list = await api.listSessions(cid);
        if (!active()) return;
        if (!list.some(row => row.id === id && row.character_id === cid) ||
            list.some(row => row.character_id && row.character_id !== cid)) {
          showToast('未找到属于当前角色的会话，请刷新存档。', 'info');
          return;
        }
        if (!loadingHistory.value || currentSessionId.value) sessions.value = list;
      } catch {
        if (active()) showToast('无法确认会话归属，已保留当前会话，请重试。', 'error');
        return;
      }
    }
    const revision = moveTo(id, true);
    if (cid) writeLastSessionId(cid, id);
    await loadHistory(id);
    if (chatRevision.value === revision && !chatUnavailable.value) broadcastCardEvent('chat_id_changed', id);
  }

  function isCreatedTarget(target: Created | null): target is Created {
    return !!target && target.revision === chatRevision.value && target.id === currentSessionId.value
      && target.characterId === currentCharacterIdValue() && !chatUnavailable.value;
  }

  async function createSession(greetingIndex = 0): Promise<Created | null> {
    const cid = currentCharacterIdValue();
    if (!cid || chatUnavailable.value || deps.generating()) return null;
    const revision = chatRevision.value;
    const active = () => currentCharacterIdValue() === cid && chatRevision.value === revision;
    creating = true;
    loadingHistory.value = true;
    try {
      const session = await api.createSession(cid, undefined, greetingIndex);
      if (!active()) return null;
      if (!session?.id || (session.character_id && session.character_id !== cid)) {
        throw new Error('新会话与所选角色不一致');
      }
      sessions.value = [session, ...sessions.value.filter(s => s.id !== session.id)];
      useComposerDraftsStore().chatDraft(cid, session.id, true);
      const target = { revision: moveTo(session.id, true), id: session.id, characterId: cid };
      writeLastSessionId(cid, session.id);
      await loadHistory(session.id);
      if (!isCreatedTarget(target)) return null;
      broadcastCardEvent('chat_created');
      broadcastCardEvent('chat_id_changed', session.id);
      if (deps.hasMessages()) broadcastCardEvent('message_swiped', 0);
      return target;
    } catch (error) {
      // 请求失败时服务端可能已经建立了会话。重试先读取列表，绝不自动重发原文。
      if (active()) fail('sessions', `新建会话失败:${(error as Error)?.message ?? error}`);
      return null;
    } finally {
      if (active()) {
        creating = false;
        loadingHistory.value = false;
      }
    }
  }

  return {
    currentSessionId, sessions, chatRevision, chatUnavailable, chatLoadFailure, loadingHistory,
    beginCharacterSelection, finishCharacterSelection, moveTo, loadSessions, loadHistory, switchSession,
    createSession, isCreatedTarget,
  };
}
