// Vitest happy-dom 全局最小补齐:happy-dom 默认未挂载 window.confirm/alert/prompt,
// 导致测试里 vi.spyOn(window, 'confirm') 抛错。此处仅在 DOM 环境且缺失时补空实现。
if (typeof window !== 'undefined') {
  if (typeof window.confirm !== 'function') {
    window.confirm = () => true;
  }
  if (typeof window.alert !== 'function') {
    window.alert = () => {};
  }
  if (typeof window.prompt !== 'function') {
    window.prompt = () => null;
  }
}
