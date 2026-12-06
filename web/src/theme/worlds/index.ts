// worlds/index.ts —— 六大跨次元世界观按需懒加载样式调度器
//
// 每套世界观的结构、材质与专属 60fps 动效独立拆成轻量 CSS 文件；
// 只有当用户激活对应世界观时才按需动态 import()，避免未启用世界观挤占首屏体积，
// 且 Vite 会自动将每套样式编成独立极小 chunk 并永久缓存。

const WORLD_LOADERS: Readonly<Record<string, () => Promise<unknown>>> = {
  mori: () => import('./mori.css'),
  glass: () => import('./glass.css'),
  proun: () => import('./proun.css'),
  cathedral: () => import('./cathedral.css'),
  clay: () => import('./clay.css'),
  book: () => import('./book.css'),
  zen: () => import('./zen.css'),
};

const loaded = new Set<string>();

/** 按需加载指定世界观的专属样式表（幂等，重复调用零开销）。 */
export function loadThemeWorldCss(id: string): Promise<void> {
  if (typeof document === 'undefined') return Promise.resolve();
  if (loaded.has(id)) return Promise.resolve();
  const loader = WORLD_LOADERS[id] ?? WORLD_LOADERS.mori;
  loaded.add(id);
  return loader()
    .then(() => undefined)
    .catch(() => {
      loaded.delete(id);
    });
}
