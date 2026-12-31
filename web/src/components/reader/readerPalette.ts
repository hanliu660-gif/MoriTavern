import type { Skin } from './opening';

// 仅对已挂载的阅读页做一次整屏混合。背景纹理和图标一起过渡，无需克隆会话节点。
export function applyReaderPalette(doc: Document, skin: Skin, dark: boolean, reduced: boolean, onApply: () => void) {
  const { body, documentElement: root } = doc;
  if (body.dataset.skin === skin && body.classList.contains('light') === !dark) return;
  let applied = false, cancelled = false;
  function commit() {
    if (applied || cancelled) return;
    applied = true;
    body.dataset.skin = skin;
    body.classList.toggle('light',!dark);
    onApply();
  }
  if (!body.dataset.skin || reduced || doc.hidden || typeof doc.startViewTransition !== 'function') {
    commit();
    return;
  }

  let active = true;
  function settle() {
    if (!active) return;
    active = false;
    delete root.dataset.readerBlend;
    commit();
  }
  try {
    root.dataset.readerBlend = '';
    const transition = doc.startViewTransition(commit);
    // 快速连切时 skipTransition 仍可能执行旧的更新函数，禁止旧回调覆盖新选择。
    void transition.ready.catch(() => {});
    void transition.finished.then(settle,settle);
    return () => {
      if (!active) return;
      cancelled = true;
      settle();
      transition.skipTransition();
    };
  } catch {
    settle();
  }
}
