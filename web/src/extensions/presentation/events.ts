import { effectScope, watch } from 'vue';
import { useAppStore } from '../../store';
import { isDark, paletteId } from '../../theme';
import type { PluginEvent, StoryMessage } from '../contract';

function hasChange(before: StoryMessage[], next: StoryMessage[]): boolean {
  return before.length !== next.length || before.some(({ id, role, content }, i) =>
    next[i].id !== id || next[i].role !== role || next[i].content !== content,
  );
}

/** 只通知稳定状态发生变动。实际可见内容由宿主在每次派发前按插件授权取快照。 */
export function bindPluginEvents(emit: (event: PluginEvent) => void): () => void {
  const store = useAppStore();
  let character = store.currentCharacterId;
  let session = store.currentSessionId;
  let revision = store.chatRevision;
  let interrupted = !!store.chatLoadFailure;
  let previous: StoryMessage[] | undefined;
  const scope = effectScope();

  scope.run(() => {
    // 捕获同一次渲染前被清空又恢复的选择。普通历史刷新不影响会话的有效绑定。
    watch([() => store.currentSessionId, () => store.chatLoadFailure], ([id, failure]) => {
      if (failure || (!id && session)) interrupted = true;
    }, { flush: 'sync' });
    watch([isDark, paletteId], ([dark]) => emit({ type: 'theme', text: dark ? 'dark' : 'light' }), { flush: 'post' });
    watch(() => {
      // 流式阶段不读取正文，也不订阅 token。只在完整历史可用时建立基线。
      if (store.chatUnavailable || store.generating) return;
      const messages: StoryMessage[] = [];
      if (store.currentSessionId) {
        for (const row of store.messages) {
          if (row.id <= 0) continue;
          if (row.streaming) return;
          messages.push({ id: row.id, role: row.role, content: row.content });
        }
      }
      return { character: store.currentCharacterId, session: store.currentSessionId, revision: store.chatRevision, messages };
    }, snap => {
      if (!snap) return;
      const changedRole = snap.character !== character;
      const changedSession = snap.session !== session ||
        (!!snap.session && (interrupted || revision !== snap.revision));
      const changedMessage = !changedRole && !changedSession && previous && hasChange(previous, snap.messages);
      character = snap.character;
      session = snap.session;
      revision = snap.revision;
      interrupted = false;
      previous = snap.messages;
      if (changedRole) emit({ type: 'character' });
      if (changedSession && scope.active) emit({ type: 'session' });
      if (changedMessage) emit({ type: 'message' });
    }, { immediate: true, flush: 'post' });
  });
  return () => {
    scope.stop();
    previous = undefined;
  };
}
