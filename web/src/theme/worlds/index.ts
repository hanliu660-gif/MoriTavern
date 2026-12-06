// worlds/index.ts —— 四大重拟物世界观按需懒加载样式调度器
//
// 聚焦 4 套高辨识实体材质世界观（森屿木屋 / 实体合成器 / 重浮雕陶瓷 / 晨露晶透），
// 每套均内置日光浅色 + 护眼深色双态材质，按需动态 import() 零首屏冗余。

const WORLD_LOADERS: Readonly<Record<string, () => Promise<unknown>>> = {
  mori: () => import('./mori.css'),
  synth: () => import('./synth.css'),
  clay: () => import('./clay.css'),
  aqua: () => import('./aqua.css'),
  glass: () => import('./glass.css'),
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
