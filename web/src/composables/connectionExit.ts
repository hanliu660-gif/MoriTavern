import type { InjectionKey } from 'vue';

export type ConnectionExit = () => Promise<'return' | 'discard' | 'stay'>;
/** 同一设置窗口内的「上一级」只离开当前表单。此注册随组件销毁。 */
export const CONNECTION_EXIT: InjectionKey<(guard: ConnectionExit) => () => void> = Symbol('connection-exit');
