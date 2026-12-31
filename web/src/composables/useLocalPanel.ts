import { onScopeDispose, ref, shallowRef, watch, type Component } from 'vue';

/** 按需加载局部面板。加载错误留在原位置，重试时不重建外层表单。 */
export function useLocalPanel<T extends Component>(active: () => boolean, load: () => Promise<{ default: T }>) {
  const component = shallowRef<T>();
  const failed = ref(false);
  let ticket = 0;
  let timer: number | undefined;
  let disposed = false;

  function cancel() {
    ticket++;
    window.clearTimeout(timer);
    timer = undefined;
  }
  async function read() {
    if (disposed || !active() || component.value || timer !== undefined) return;
    failed.value = false;
    const request = ++ticket;
    const reject = () => {
      if (request !== ticket) return;
      cancel();
      failed.value = true;
    };
    timer = window.setTimeout(reject, 10_000);
    try {
      const module = await load();
      if (request !== ticket || !active()) return;
      cancel();
      component.value = module.default;
    } catch {
      reject();
    }
  }
  watch(active, visible => {
    if (visible) void read();
    else {
      cancel();
      failed.value = false;
    }
  }, { immediate: true, flush: 'sync' });
  onScopeDispose(() => {
    disposed = true;
    cancel();
  });
  return { component, failed, retry: () => { void read(); } };
}
