interface EditorGuard {
  editor: { readonly value: unknown };
  leaveEditor(): Promise<boolean>;
}

/** 先把桌面壳的关闭请求交给编辑器。用户处理草稿时，新的点击不应触发强制退出。 */
export function desktopCloseHandler(
  plugins: EditorGuard,
  cancelNativeClose: () => Promise<void>,
  openConfirmation: () => void,
  showEditorError: () => void,
) {
  let asking = false;
  return async () => {
    if (!asking && !plugins.editor.value) {
      openConfirmation();
      return;
    }
    void cancelNativeClose().catch(() => {
      console.warn('窗口关闭状态未能重置，请先保存草稿。');
    });
    if (asking) return;
    asking = true;
    try {
      if (await plugins.leaveEditor() && !plugins.editor.value) openConfirmation();
    } catch {
      showEditorError();
    } finally {
      asking = false;
    }
  };
}

