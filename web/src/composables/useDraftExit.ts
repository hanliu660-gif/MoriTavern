import { askConfirm } from './useFeedback';

// 仅在实际离开编辑器时比较草稿。保存、导入或确认中不重复处理返回。
export function useDraftExit(label: string, busy: () => boolean, dirty: () => boolean) {
  let confirming = false;
  return async (leave: () => void) => {
    if (confirming || busy()) return;
    if (!dirty()) return leave();
    confirming = true;
    try {
      if (await askConfirm({
        title: '放弃未保存的修改？',
        message: `${label}有未保存的内容。离开后将丢失这些修改。`,
        confirmText: '放弃修改', cancelText: '继续编辑', danger: true,
      }) && !busy()) leave();
    } finally {
      confirming = false;
    }
  };
}
