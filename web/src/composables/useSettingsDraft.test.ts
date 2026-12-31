import { effectScope, reactive } from 'vue';
import { expect, it } from 'vitest';
import { useSettingsDraft } from './useSettingsDraft';

it('异步读取只刷新未改动字段，保存回执只规范化仍与本次提交相同的输入', () => {
  const scope = effectScope();
  try {
    scope.run(() => {
      const saved = reactive({ title: '初始', count: 1, enabled: false });
      const { draft, markSaved } = useSettingsDraft(() => ({ ...saved }));
      draft.title = '  草稿  ';
      Object.assign(saved, { title: '远端', count: 2, enabled: true });
      expect({ ...draft }).toEqual({ title: '  草稿  ', count: 2, enabled: true });
      draft.count = 90;
      const submitted = { ...draft };
      draft.count = 30;
      Object.assign(saved, { title: '草稿', count: 64, enabled: false });
      markSaved(submitted);
      expect({ ...draft }).toEqual({ title: '草稿', count: 30, enabled: false });
      expect(saved.count).toBe(64);
      saved.title = '新标题';
      expect(draft.title).toBe('新标题');
    });
  } finally {
    scope.stop();
  }
});
