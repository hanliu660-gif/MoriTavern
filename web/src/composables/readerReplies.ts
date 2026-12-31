import type { ComputedRef, InjectionKey } from 'vue';
import type { QuickReplyRecord } from '../api';

// 只有阅读器提供当前会话的输入控制器。独立编辑器只管理回复。
export const READER_REPLIES: InjectionKey<{
  blocked: ComputedRef<boolean>;
  use: (reply: QuickReplyRecord) => void;
}> = Symbol('reader-replies');
