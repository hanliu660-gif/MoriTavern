// 独立库在启动 HTML 的首个 head 标记声明随机库编号。同一文档不热切库，
// 固定本次加载的作用域，避免旧异步回执或运行期 DOM 改动写入另一份资料。
const libraryId = typeof document === 'undefined'
  ? ''
  : document.head?.querySelector<HTMLMetaElement>('meta[name="mori-library-id"]')?.content;
const prefix = libraryId ? 'mori.library.v1:' + encodeURIComponent(libraryId) + ':' : '';

/** 仅用于资料内容、授权与诊断。原库和未声明编号的桌面端继续沿用已有键。 */
export function libraryScopedKey(key: string): string {
  return prefix + key;
}
