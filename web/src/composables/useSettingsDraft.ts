import { shallowReactive, watch } from 'vue';

/** 扁平设置的本地草稿。异步加载只刷新未编辑的项，确认保存后再读取服务端规范化的值。 */
export function useSettingsDraft<T extends Record<string, string | number | boolean>>(read: () => T) {
  const draft: T = shallowReactive(read());

  function update(current: T, previous: T): void {
    for (const key in current) {
      if (Object.is(draft[key], previous[key])) draft[key] = current[key];
    }
  }

  watch(read, update, { flush: 'sync' });
  return { draft, markSaved: (sent: T) => update(read(), sent) };
}
