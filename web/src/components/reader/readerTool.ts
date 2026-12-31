import { defineAsyncComponent, defineComponent, h, ref, shallowRef, type Component } from 'vue';

// 保留原组件实例，避免折叠或被其他弹窗遮住时丢掉用户刚才的决定。
export function useReaderTool<T extends Component>(fetchTool: () => Promise<{ default: T }>) {
  const component = shallowRef<T>();
  const failed = ref(false);
  let pending = false;
  async function load() {
    if (component.value || pending) return;
    pending = true;
    failed.value = false;
    try {
      component.value = (await fetchTool()).default;
    } catch {
      failed.value = true;
    } finally {
      pending = false;
    }
  }
  return { component, failed, load };
}

// 抽屉与档案的标题、关闭及返回由外层同步提供。异步子页仍需把 busy/dirty 直接暴露给父组件。
export function readerPage<T extends Component>(loader: () => Promise<{ default: T }>, retryClass = 'linky') {
  const retry = shallowRef<() => void>();
  const loadingComponent = defineComponent({
    inheritAttrs: false,
    setup: () => () => retry.value
      ? h('p', { role: 'alert', class: 'tip' }, [
        '此页暂时无法打开。',
        h('button', {
          type: 'button', class: retryClass,
          onClick() {
            const run = retry.value;
            retry.value = undefined;
            run?.();
          },
        }, '重试'),
      ])
      : h('p', { role: 'status', class: 'tip' }, '正在载入…'),
  });
  return defineAsyncComponent<T>({
    loader: async () => (await loader()).default,
    loadingComponent,
    delay: 0,
    onError: (_error, reload) => { retry.value = reload; },
  });
}
