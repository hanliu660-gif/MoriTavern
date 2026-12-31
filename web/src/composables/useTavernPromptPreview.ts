import { ref } from 'vue';
import { useAppStore } from '../store';
import { storeToRefs } from 'pinia';
import * as api from '../api';

export function useTavernPromptPreview() {
  const store = useAppStore();
  const { currentSessionId, currentCharacterId } = storeToRefs(store);
  const promptPreview = ref<api.PromptPreview | null>(null);
  const previewLoading = ref(false);
  const previewError = ref('');

  let latest = 0;
  async function loadPromptPreview(): Promise<void> {
    const request = ++latest;
    const session = currentSessionId.value;
    const character = currentCharacterId.value;
    const current = () => request === latest
      && currentSessionId.value === session && currentCharacterId.value === character;
    previewLoading.value = true;
    previewError.value = '';
    promptPreview.value = null;
    try {
      const next = await api.getPromptPreview(session ?? undefined, character ?? undefined);
      if (current()) promptPreview.value = next;
    } catch (error) {
      if (current()) previewError.value = '预览加载失败，' + (error as Error).message;
    } finally {
      if (request === latest) previewLoading.value = false;
    }
  }

  return { promptPreview, previewLoading, previewError, loadPromptPreview };
}
