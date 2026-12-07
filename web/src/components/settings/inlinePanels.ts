// 综合设置右侧原地内嵌面板的懒加载组件表（独立于 web/src/modals.ts，彻底解除
// modals.ts <-> SettingsHub.vue 运行时循环；Vite 会将同路径动态 import 复用为同一异步 chunk）。
import type { Component } from 'vue';
import { lazyModal } from '../../asyncModal';
import type { useUiPrefsStore } from '../../stores/uiPrefs';

export type UiModalFlag = Parameters<ReturnType<typeof useUiPrefsStore>['openPanelFromSettings']>[0];

export const INLINE_PANEL_FLAG: Record<string, UiModalFlag> = {
  imageGallery: 'imageGalleryOpen',
  groupChat: 'groupChatOpen',
  phoneSim: 'phoneSimOpen',
  worldbooks: 'worldBooksOpen',
  prompts: 'promptsOpen',
  scripts: 'scriptsOpen',
  quickReplies: 'quickRepliesOpen',
  contracts: 'contractsOpen',
  memory: 'memoryOpen',
  records: 'chatRecordsOpen',
  importBundle: 'importBundleOpen',
  assets: 'assetsOpen',
  macros: 'macrosOpen',
  events: 'eventsOpen',
  optimize: 'optimizeOpen',
  repoIndex: 'repoIndexOpen',
};

export const INLINE_MODAL_COMPONENTS: Partial<Record<UiModalFlag, Component>> = {
  worldBooksOpen: lazyModal(() => import('../WorldBooksModal.vue'), '世界书', 'worldBooksOpen'),
  chatRecordsOpen: lazyModal(() => import('../ChatRecords.vue'), '聊天记录', 'chatRecordsOpen'),
  assetsOpen: lazyModal(() => import('../AssetsModal.vue'), '附件管理', 'assetsOpen'),
  importBundleOpen: lazyModal(() => import('../ImportBundleModal.vue'), '综合导入', 'importBundleOpen'),
  contractsOpen: lazyModal(() => import('../ContractsModal.vue'), '契约编辑', 'contractsOpen'),
  promptsOpen: lazyModal(() => import('../PromptManager.vue'), '提示词管理', 'promptsOpen'),
  scriptsOpen: lazyModal(() => import('../ScriptsModal.vue'), '脚本管理', 'scriptsOpen'),
  macrosOpen: lazyModal(() => import('../MacrosModal.vue'), '宏调试', 'macrosOpen'),
  eventsOpen: lazyModal(() => import('../DevToolsModal.vue'), '事件监控', 'eventsOpen'),
  optimizeOpen: lazyModal(() => import('../OptimizeModal.vue'), '优化面板', 'optimizeOpen'),
  memoryOpen: lazyModal(() => import('../MemoryModal.vue'), '记忆库', 'memoryOpen'),
  repoIndexOpen: lazyModal(() => import('../RepoIndexModal.vue'), '仓库索引', 'repoIndexOpen'),
  quickRepliesOpen: lazyModal(() => import('../QuickRepliesModal.vue'), '快速回复', 'quickRepliesOpen'),
  imageGalleryOpen: lazyModal(() => import('../image-gen/ImageGalleryModal.vue'), '艺术画廊', 'imageGalleryOpen'),
  groupChatOpen: lazyModal(() => import('../GroupChatModal.vue'), '多角色群聊', 'groupChatOpen'),
  phoneSimOpen: lazyModal(() => import('../PhoneSimModal.vue'), '剧情小手机', 'phoneSimOpen'),
};
