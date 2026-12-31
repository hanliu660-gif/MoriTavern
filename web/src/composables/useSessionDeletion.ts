import { ref } from 'vue';
import { useAppStore } from '../store';
import { askConfirm, showToast, type ConfirmOptions } from './useFeedback';

/** 从确认到刷新期间只允许一次删除。确认框打开后生成状态仍可能变化，以 store 的结果为准。 */
export function useSessionDeletion() {
  const store = useAppStore();
  const deleting = ref(false);
  const generatingHint = '正在生成回复，请在生成结束后删除会话';

  async function confirmDelete(
    id: string,
    options: ConfirmOptions,
    success: string,
    refresh?: () => Promise<void>,
  ): Promise<void> {
    if (deleting.value) return;
    if (store.chatUnavailable) {
      showToast('请先恢复会话，再执行删除。', 'info');
      return;
    }
    const revision = store.chatRevision;
    if (store.generating) {
      showToast(generatingHint, 'info');
      return;
    }
    deleting.value = true;
    try {
      if (!(await askConfirm({ ...options, danger: true }))) return;
      if (revision !== store.chatRevision || store.chatUnavailable) {
        showToast('会话已变化，请重新确认。', 'info');
        return;
      }
      if (!(await store.deleteSession(id))) {
        showToast(store.generating ? generatingHint : '正在处理其他会话操作，请稍后再删除', 'info');
        return;
      }
      showToast(success, 'success');
      await refresh?.();
    } catch (e: unknown) {
      showToast(`删除失败：${e instanceof Error ? e.message : String(e)}`, 'error');
    } finally {
      deleting.value = false;
    }
  }

  return { deleting, confirmDelete };
}
