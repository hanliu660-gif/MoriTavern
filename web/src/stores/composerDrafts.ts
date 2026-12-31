// 聊天文字按角色和会话保存在本机。附件与发送状态只留在内存。
import { reactive, ref } from 'vue';
import { defineStore } from 'pinia';
import { libraryScopedKey } from '../libraryScope';

export interface ChatDraft {
  text: string;
  attachments: File[];
  sending: boolean;
}

const CHAT_PREFIX = libraryScopedKey('mori.chat-draft.v1:');

export const useComposerDraftsStore = defineStore('composerDrafts', () => {
  const chatDrafts = reactive(new Map<string, ChatDraft>());
  const draftStorageFailed = ref(false);
  const keys = new WeakMap<ChatDraft, string>();
  const knownOwners = new Set<string | null>();
  const changedDuringSend = new WeakSet<ChatDraft>();

  function readText(key: string): string {
    try {
      return localStorage.getItem(CHAT_PREFIX + key) ?? '';
    } catch {
      draftStorageFailed.value = true;
      return '';
    }
  }

  function saveText(key: string, text: string): boolean {
    try {
      if (text) localStorage.setItem(CHAT_PREFIX + key, text);
      else localStorage.removeItem(CHAT_PREFIX + key);
      return true;
    } catch {
      draftStorageFailed.value = true;
      return false;
    }
  }

  function chatDraft(
    characterId: string | null, sessionId: string | null, inheritUnbound = !knownOwners.has(characterId),
  ): ChatDraft {
    // 首次恢复或明确新建才能承接未绑定草稿。切到已有存档不能捡走另一份文字和附件。
    if (sessionId) knownOwners.add(characterId);
    const key = JSON.stringify([characterId, sessionId]);
    const existing = chatDrafts.get(key);
    if (existing) return existing;
    // 首条发送会先创建会话。优先恢复已绑定的文字，避免被切角色时的临时空草稿覆盖。
    const saved = readText(key);
    const unboundKey = JSON.stringify([characterId, null]);
    const unbound = inheritUnbound && sessionId && !saved ? chatDrafts.get(unboundKey) : undefined;
    const inherited = inheritUnbound && sessionId && !saved && !unbound ? readText(unboundKey) : '';
    const draft = unbound ?? reactive<ChatDraft>({ text: saved || inherited, attachments: [], sending: false });
    chatDrafts.set(key, draft);
    keys.set(draft, key);
    if (unbound || inherited) {
      chatDrafts.delete(unboundKey);
      if (draft.text && saveText(key, draft.text) && readText(unboundKey) === draft.text) saveText(unboundKey, '');
    }
    return draft;
  }

  /** 群聊转单聊只改变归属，保留同一会话及其未发送附件。目标已有草稿时不覆盖。 */
  function reassignChatDraft(sessionId: string, previousId: string, nextId: string): boolean {
    if (previousId === nextId) return true;
    const previous = chatDraft(previousId, sessionId, false);
    if (!previous.text && !previous.attachments.length) return true;
    const nextKey = JSON.stringify([nextId, sessionId]);
    const existing = chatDrafts.get(nextKey);
    if (existing?.text || existing?.attachments.length || existing?.sending || readText(nextKey)) return false;
    const priorKey = JSON.stringify([previousId, sessionId]);
    if (existing) keys.delete(existing);
    chatDrafts.delete(priorKey);
    chatDrafts.set(nextKey, previous);
    keys.set(previous, nextKey);
    if (previous.text && saveText(nextKey, previous.text) && readText(priorKey) === previous.text) saveText(priorKey, '');
    return true;
  }

  // 仅脚本回填生成标记。手动输入即失效，即使新文字与旧文字相同。
  const cardFills = new WeakMap<ChatDraft, symbol>();
  function fillCardText(draft: ChatDraft, text: string): void {
    setChatText(draft, text);
    cardFills.set(draft, Symbol());
  }
  async function sendCardText(
    draft: ChatDraft, text: string, send: (value: string) => Promise<{ accepted: boolean }>,
  ): Promise<void> {
    const marker = cardFills.get(draft);
    const original = draft.text;
    const result = await send(text || '开始游戏');
    if (result.accepted && marker && cardFills.get(draft) === marker && text.trim() && original.trim() === text.trim()) {
      acceptChatSend(draft, original, []);
    }
  }
  function setChatText(draft: ChatDraft, text: string): void {
    cardFills.delete(draft);
    if (draft.sending) changedDuringSend.add(draft);
    draft.text = text;
    const key = keys.get(draft);
    if (key) saveText(key, text);
  }

  /** 删除会话或角色时也清理本次启动尚未打开的草稿。仅枚举本功能的键，不读取其他内容。 */
  function removeChatDrafts(target: { sessionId: string } | { characterId: string }): void {
    const allKeys = new Set(chatDrafts.keys());
    try {
      for (let i = 0; i < localStorage.length; i++) {
        const name = localStorage.key(i);
        if (name?.startsWith(CHAT_PREFIX)) allKeys.add(name.slice(CHAT_PREFIX.length));
      }
    } catch {
      draftStorageFailed.value = true;
    }
    for (const key of allKeys) {
      let pair: unknown;
      try { pair = JSON.parse(key); } catch { continue; }
      if (!Array.isArray(pair) || pair.length !== 2) continue;
      if ('sessionId' in target ? pair[1] !== target.sessionId : pair[0] !== target.characterId) continue;
      const draft = chatDrafts.get(key);
      if (draft) keys.delete(draft);
      chatDrafts.delete(key);
      saveText(key, '');
    }
  }

  function setChatAttachments(draft: ChatDraft, files: File[]): void {
    draft.attachments = files;
  }
  function setSending(draft: ChatDraft, value: boolean): void {
    changedDuringSend.delete(draft);
    draft.sending = value;
  }
  function acceptChatSend(draft: ChatDraft, originalText: string, sentFiles: readonly File[]): void {
    if (!changedDuringSend.has(draft) && draft.text === originalText) {
      // 另一窗口可能在等待回执时写入同一会话。只清掉自己仍持有的那一版。
      const key = keys.get(draft);
      cardFills.delete(draft);
      draft.text = '';
      if (key && readText(key) === originalText) saveText(key, '');
    }
    const sent = new Set(sentFiles);
    draft.attachments = draft.attachments.filter((file) => !sent.has(file));
  }

  // 退出时复查所有已打开会话，避免把其他标签页覆盖的文字或一次失败当作已保存。
  function exitDrafts() {
    let text: 'empty' | 'saved' | 'unsafe' = 'empty';
    let attachments = false;
    for (const [key, draft] of chatDrafts) {
      if (draft.attachments.length) attachments = true;
      if (!draft.text) continue;
      if (readText(key) !== draft.text) text = 'unsafe';
      else if (text === 'empty') text = 'saved';
    }
    return { text, attachments };
  }

  return {
    exitDrafts,
    chatDrafts,
    draftStorageFailed,
    removeChatDrafts,
    reassignChatDraft,
    chatDraft,
    setChatText,
    fillCardText,
    sendCardText,
    setChatAttachments,
    setSending,
    acceptChatSend,
  };
});
