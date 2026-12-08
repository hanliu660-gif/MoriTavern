// dom-rpc-host.ts — L3 宿主安全样式与 #chat data-* 属性桥接出口（复用 L1 hostStyleBridge）
export {
  applyHostChatDataAttr,
  cleanupHostStyleBridge,
  upsertHostScopedStyle,
} from '../utils/hostStyleBridge';
