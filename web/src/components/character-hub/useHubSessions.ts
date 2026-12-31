import { computed, ref, watch, type Ref } from 'vue';
import * as api from '../../api';
import type { CharacterOverview, CharacterSessionSummary } from '../../api/characterHub';
import { useAppStore } from '../../store';
import { importSessionFile, type ImportOwner } from '../../composables/chatImport';
import { useSessionDeletion } from '../../composables/useSessionDeletion';
import { askConfirm, askPrompt, showToast } from '../../composables/useFeedback';
export type HubSession = api.SessionWithCharacter & Partial<CharacterSessionSummary>;
export type ChatFormat = 'json' | 'jsonl' | 'html' | 'md';

export function useHubSessions(
  character: Ref<api.CharacterRecord | null>, overview: Ref<CharacterOverview | null>,
  loadOverview: () => Promise<void>, returnToChat: () => void,
) {
  const store = useAppStore();
  const { deleting, confirmDelete } = useSessionDeletion();
  const all = ref(false);
  const others = ref<HubSession[]>([]);
  const fetching = ref(false);
  const working = ref(false);
  const error = ref('');
  const busy = computed(() => working.value || deleting.value);
  const greetingPickerOpen = ref(false);
  const importInput = ref<HTMLInputElement>();
  let target: ImportOwner | undefined;
  let request = 0;

  const local = computed<HubSession[]>(() => {
    const c = character.value;
    if (!c || overview.value?.character_id !== c.id) return [];
    return overview.value.sessions.map(s => ({ ...s, character_id: c.id, character_name: c.chara_name || c.name }));
  });
  const rows = computed(() => all.value ? others.value : local.value);

  async function loadAll() {
    const seq = ++request;
    fetching.value = true;
    error.value = '';
    try {
      const list = await api.listAllSessions();
      if (request === seq) others.value = list;
    } catch {
      if (request === seq) {
        others.value = [];
        error.value = '无法加载全部会话，请刷新重试。';
      }
    } finally {
      if (request === seq) fetching.value = false;
    }
  }
  watch(all, value => {
    if (value) void loadAll();
    else { request++; fetching.value = false; error.value = ''; others.value = []; }
  });
  watch(() => character.value?.id, () => { all.value = false; error.value = ''; target = undefined; });

  async function refresh() {
    await Promise.all([loadOverview(), all.value && loadAll()]);
  }

  async function run(action: () => Promise<void>) {
    if (busy.value) return;
    working.value = true;
    error.value = '';
    try { await action(); }
    catch (e) { error.value = e instanceof Error ? e.message : String(e); }
    finally { working.value = false; }
  }

  function checkIdle() {
    if (store.generating) throw new Error('正在生成回复，请在结束后操作。');
  }

  function enter(id: string, session?: HubSession, create = false) {
    return run(async () => {
      checkIdle();
      if (session && session.character_id !== id) throw new Error('存档与角色不一致，请刷新后重试。');
      if (store.currentCharacterId !== id || (session && store.chatLoadFailure === 'sessions')) {
        if (session) await store.selectCharacter(id, { sessionId: session.id });
        else if (create) await store.selectCharacter(id, { deferFirstSession: true });
        else await store.selectCharacter(id);
      } else if (session && session.id !== store.currentSessionId) {
        await store.switchSession(session.id);
      } else if (store.chatLoadFailure) {
        await store.retryDataLoad();
      }
      checkIdle();
      if (store.currentCharacterId !== id || (session && store.currentSessionId !== session.id)) {
        throw new Error('未能打开指定角色或存档，请刷新后重试。');
      }
      if (store.chatUnavailable) throw new Error('会话未加载完成，请重试。');
      if (create) {
        if (store.currentGreetings.length > 1) {
          greetingPickerOpen.value = true;
          return;
        }
        const previous = store.currentSessionId;
        await store.newSession();
        if (store.currentCharacterId !== id || !store.currentSessionId ||
            store.currentSessionId === previous || store.chatUnavailable) {
          throw new Error('未能打开新会话，请刷新后重试。');
        }
      }
      returnToChat();
    });
  }

  function rename(s: HubSession) {
    return run(async () => {
      const next = (await askPrompt({
        title: '重命名存档', message: s.character_name || '所选角色',
        defaultValue: s.title, placeholder: '例如：雨夜重逢', confirmText: '保存',
      }))?.trim();
      if (!next || next === s.title) return;
      if (!await store.renameSession(s.id, next)) throw new Error('存档未就绪，请加载成功后重试。');
      await refresh();
      showToast('已更新存档名称', 'success');
    });
  }

  function remove(s: HubSession) {
    if (busy.value) return;
    return confirmDelete(s.id, {
      title: '删除聊天存档',
      message: `确定删除「${s.character_name || '未知角色'}」的「${s.title || '未命名会话'}」（${s.message_count ?? 0} 条消息）吗？删除后无法恢复。`,
      confirmText: '确认删除',
    }, '已删除聊天存档', refresh);
  }

  function chooseFile(row?: HubSession, ownerId?: string) {
    const c = ownerId ? store.characters.find(item => item.id === ownerId) : character.value;
    if (!c || busy.value || store.generating) return;
    target = row ? {
      characterId: row.character_id, name: row.character_name || '未知角色',
      replace: { id: row.id, title: row.title, count: row.message_count ?? 0 },
    } : { characterId: c.id, name: c.chara_name || c.name };
    importInput.value?.click();
  }

  async function importFile(event: Event) {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    const owner = target;
    input.value = '';
    target = undefined;
    if (!file || !owner) return;
    await run(async () => {
      let confirmed = false;
      try {
        const result = await importSessionFile(file, owner, async opts => {
          if (!await askConfirm(opts)) return false;
          checkIdle();
          const old = owner.replace;
          if (old) {
            const latest = (await api.listAllSessions()).find(s => s.id === old.id);
            if (!latest || latest.title !== old.title || latest.message_count !== old.count ||
                latest.character_id !== owner.characterId) throw new Error('目标会话已变化，请重新选择文件并确认。');
          }
          checkIdle();
          confirmed = true;
          return true;
        });
        if (!result) return;
        showToast(`已为「${owner.name}」导入「${result.title}」，共 ${result.count} 条消息。`, 'success');
        try {
          if (store.currentSessionId === result.id) await store.loadHistory(result.id, true);
          if (store.currentCharacterId === owner.characterId) await store.loadSessions(owner.characterId);
        } catch { throw new Error('已导入，但刷新失败。请重新打开会话，勿重复导入。'); }
      } finally {
        if (confirmed) await refresh();
      }
    });
  }

  function exportSession(s: HubSession, format: ChatFormat) {
    return run(async () => {
      const { id, character_name, title } = s;
      const { exportHubSession } = await import('./hubExports');
      await exportHubSession({ id, character_name, title }, format);
    });
  }

  return { all, local, rows, fetching, busy, error, greetingPickerOpen, importInput,
    refresh, enter, rename, remove, chooseFile, importFile, exportSession };
}
