// types.ts — 统一 JSR v4.13.0 运行时模块类型出口（复用 L1 tavernRuntimeTypes）
export {
  IFRAME_EVENTS,
  TAVERN_EVENTS,
  fromV3OrV2WorldbookPatch,
  toV3WorldbookEntry,
  type CharWorldbooks,
  type HelperChatMessage,
  type HelperChatMessageSwiped,
  type SlashExecResult,
  type SnapshotChatMessage,
  type TavernRuntimeDelta,
  type TavernRuntimeSnapshot,
  type V3WorldbookEntry,
  type V3WorldbookPositionType,
  type V3WorldbookSecondaryLogic,
  type V3WorldbookStrategyType,
  type VariableOption,
  type VariableScope,
} from '../../utils/tavernRuntimeTypes';

export type CompatRuntimeMode = 'sandbox' | 'resource-frame' | 'render-frame';

export interface UnifiedCompatOptions {
  /** 目标隔离运行时类别 */
  mode: CompatRuntimeMode;
  /** 宿主-框架通信 channel */
  channel: string;
  /** 可选固定 nonce（sandbox 模式静态内联；resource/render 框架可留空由帧内 bootNonce 读取） */
  nonce?: string;
  /** 可选初始运行时快照（也可由模板在 boot 消息里挂到 window.__KD_RUNTIME_SNAPSHOT__） */
  snapshot?: import('../../utils/tavernRuntimeTypes').TavernRuntimeSnapshot | null;
  /** 是否安装虚拟宿主文档样式/属性/#send_textarea/头像桥（resource-frame/render-frame 默认开启） */
  installDomViewport?: boolean;
}
