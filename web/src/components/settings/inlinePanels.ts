// 独立编辑器统一从 modals.ts 加载，仅在此维护来源跳转。
import type { ModalFlag } from '../../modals';

export const INLINE_PANEL_FLAG: Readonly<Record<string, ModalFlag>> = {
  imageGallery: 'imageGalleryOpen',
  groupChat: 'groupChatOpen',
  phoneSim: 'phoneSimOpen',
  worldbooks: 'worldBooksOpen',
  scripts: 'scriptsOpen',
  quickReplies: 'quickRepliesOpen',
  memory: 'memoryOpen',
  importBundle: 'importBundleOpen',
  macros: 'macrosOpen',
  events: 'eventsOpen',
  optimize: 'optimizeOpen',
};
