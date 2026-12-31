// 运行平台判定:区分「浏览器 / 桌面 Tauri 壳 / Android Tauri 壳」。
//
// 为什么用 UA 判 Android 而不是插件:@tauri-apps/plugin-os 未安装(本机网络拉不到
// 新依赖),而 Android WebView 的 UA 必含 "Android",对本应用自身足够可靠。
// 桌面端 UA 不含 Android,判定为 false,行为与改动前完全一致。
//
// 用途:
//  - exportFile:Android 走「写缓存 + 分享 Intent」,桌面走保存对话框;
//  - 消息正文外链:Android/桌面都交给系统浏览器打开,避免 WebView 导航走 SPA;
//  - 生成回复时保活:仅 Android 需要前台服务;
//  - 原生已处理 insets,Web 侧据此归零 safe-area 兜底。

/** 是否运行在 Tauri 壳内(桌面或 Android) */
export const inTauri: boolean =
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** 是否 Android 平台(UA 判定;浏览器/桌面均为 false) */
export const isAndroid: boolean =
  typeof navigator !== 'undefined' && /Android/i.test(navigator.userAgent);

/** 是否 Android Tauri 壳(需要走原生桥的场景) */
export const isAndroidTauri: boolean = inTauri && isAndroid;

/** 桌面客户端和电脑浏览器直达主界面，手机浏览器沿用移动端流程。 */
export const isDesktop = !isAndroid && (inTauri || typeof navigator === 'undefined'
  || !/iPhone|iPad|iPod|Mobile/i.test(navigator.userAgent));

/**
 * 请求壳重启应用(数据位置切换后必须重启:数据根在服务启动期绑定)。
 * 浏览器/独立 server 没有壳可重启,返回 false,由调用方提示用户手动重启。
 */
export async function restartApp(): Promise<boolean> {
  if (!inTauri) return false;
  const { emit } = await import('@tauri-apps/api/event');
  await emit('kedai://restart-app');
  return true;
}

/** 只触发原生确认。导入目录由用户通过 Android 系统选择器指定。 */
export async function requestLegacyLibraryImport(): Promise<boolean> {
  if (!isAndroidTauri) return false;
  const { emit } = await import('@tauri-apps/api/event');
  await emit('kedai://import-legacy-library');
  return true;
}
