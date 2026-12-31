import type { UiMessage } from '../sseReducer';
import { askConfirm, showToast } from '../composables/useFeedback';

interface GreetingStore {
  currentCharacterId: string | null;
  currentSessionId: string | null;
  currentGreetings: readonly string[];
  sessions: readonly { id: string; title?: string | null }[];
  messages: readonly UiMessage[];
  generating: boolean;
  chatUnavailable: boolean;
  chatRevision: number;
  newSession: (index: number) => Promise<void>;
  switchGreeting: (index: number, greetings: readonly string[]) => Promise<void>;
}

export const GREETING_PROTECTED = '已保留当前会话。请在菜单中选择更换开场，确认后新建会话。';
const ORIGINAL_FIELDS = new Set(['ts', 'first_mes', 'mvu']);

/** 和服务端按原始正文及来源标记核对。宏展开、历史虚拟列表均不参与判断。 */
export function canReplaceGreeting(messages: readonly UiMessage[], greetings: readonly string[]): boolean {
  if (messages.length === 0) return true;
  const first = messages[0];
  return messages.length === 1 && first.id > 0 && first.role === 'assistant' &&
    !first.streaming && !first.reasoning && first.extra?.first_mes === true &&
    Object.keys(first.extra).every(key => ORIGINAL_FIELDS.has(key)) && greetings.includes(first.content);
}

/** 只有用户点选并确认后，才可为已有剧情另开会话。卡片调用直接走 store 的原位更换。 */
export async function pickChatGreeting(store: GreetingStore, index: number, mode: 'new' | 'switch'): Promise<boolean> {
  const { currentSessionId: sid, currentCharacterId: cid, chatRevision: revision } = store;
  if (!cid || store.chatUnavailable || store.generating) return false;
  const greetings = [...store.currentGreetings];
  if (!Number.isInteger(index) || !greetings[index]) return false;
  const count = store.messages.length;
  const first = store.messages[0];
  const firstText = first?.content;
  const replace = mode === 'switch' && canReplaceGreeting(store.messages, greetings);
  try {
    if (mode === 'switch') {
      if (!sid) return false;
      const name = store.sessions.find(session => session.id === sid)?.title || '当前会话';
      const agreed = await askConfirm(replace ? {
        title: '更换当前会话的开场？',
        message: '将为「' + name + '」更换开场，其他会话保持不变。',
        confirmText: '更换开场',
      } : {
        title: '用所选开场新建会话？',
        message: '完整保留「' + name + '」的 ' + count + ' 条消息，并用所选开场新建会话。',
        confirmText: '保留原会话并新建',
      });
      if (!agreed) return false;
      if (store.chatRevision !== revision || store.currentSessionId !== sid || store.currentCharacterId !== cid ||
          store.chatUnavailable || store.generating || count !== store.messages.length ||
          store.messages[0] !== first || first?.content !== firstText || canReplaceGreeting(store.messages, store.currentGreetings) !== replace ||
          store.currentGreetings.length !== greetings.length || greetings.some((line, i) => line !== store.currentGreetings[i])) {
        showToast('角色或会话已变化，请重新选择开场。', 'error');
        return false;
      }
    }
    if (replace) await store.switchGreeting(index, greetings);
    else await store.newSession(index);
    return !store.chatUnavailable && store.currentCharacterId === cid && !!store.currentSessionId &&
      (replace ? store.currentSessionId === sid : store.currentSessionId !== sid);
  } catch (error) {
    const reason = error instanceof Error ? error.message : '请刷新会话后重试。';
    showToast((replace ? '更换开场失败。' : '新建会话失败。') + reason, 'error');
    return false;
  }
}
