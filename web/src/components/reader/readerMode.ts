import { inject, type Ref } from 'vue';

// 独立挂载的弹窗只显示自己的关闭按钮。
export function useReaderMode() {
  return inject<Readonly<Ref<boolean>> | null>('readerMode', null);
}
