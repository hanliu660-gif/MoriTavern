// 四套材质同属一份样式，切换时只更新根元素的配色标记。网络恢复后允许重试。
let loading: Promise<void> | undefined;

export function loadThemeWorldCss(): Promise<void> {
  if (typeof document === 'undefined') return Promise.resolve();
  return loading ??= import('./illustrated.css')
    .then(() => undefined)
    .catch(() => { loading = undefined; });
}
