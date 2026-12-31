// 档案可以属于未打开的角色。跨弹窗只传一次目标，编辑期间不随底层聊天切换。
import { defineStore } from 'pinia';
import { ref, watch } from 'vue';
import { useUiPrefsStore } from './uiPrefs';

type HubTab = ReturnType<typeof useUiPrefsStore>['characterHubTab'];
type Editor = 'worldBooksOpen' | 'scriptsOpen';

export const useCharacterEditor = defineStore('app.characterEditor', () => {
  const ui = useUiPrefsStore();
  const pending = ref<{ flag: Editor; id: string; shelf: boolean; tab?: HubTab } | null>(null);

  // 编辑器懒加载失败或提前关闭时也要丢弃旧目标。
  watch(() => pending.value && ui[pending.value.flag], open => {
    if (!open) pending.value = null;
  }, { flush: 'sync' });

  function open(flag: Editor, id: string, tab?: HubTab) {
    const shelf = ui.bookshelfOpen;
    if (shelf) ui.closeBookshelf();
    window.dispatchEvent(new CustomEvent('kedai:open-modal', { detail: flag }));
    if (ui[flag]) pending.value = { flag, id, tab, shelf };
    else if (tab) {
      if (shelf) ui.openBookshelf();
      ui.openCharacterHub(id, tab);
    }
  }

  function take(flag: Editor, fallback: string | null) {
    const target = pending.value?.flag === flag ? pending.value : null;
    if (target) pending.value = null;
    return {
      id: target?.id ?? fallback,
      back() {
        if (!target?.tab) return;
        if (target.shelf) ui.openBookshelf();
        ui.openCharacterHub(target.id, target.tab);
      },
    };
  }

  return { open, take };
});
