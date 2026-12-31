// @vitest-environment happy-dom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { afterEach, expect, it, vi } from 'vitest';
import { useAppStore } from '../../store';
import type { CharacterRecord } from '../../api';
import * as stats from '../../api/phase3';
import { normalizeTags } from './characterCatalog';
import { useVolume } from './library';
import Pages from './Pages.vue';

enableAutoUnmount(afterEach);
afterEach(() => vi.restoreAllMocks());
function character(n: number): CharacterRecord {
  return {
    id: 'c' + n, chara_name: '镜湖', name: 'lake', description: '薄雾 ' + n,
    avatar_path: null, file_path: '', created_at: '', tags: [' 松枝 ', '松枝', '标签' + n],
  };
}
function catalog(page: string, records: CharacterRecord[]) {
  setActivePinia(createPinia());
  const store = useAppStore();
  store.characters = records;
  const select = vi.spyOn(store, 'selectCharacter').mockResolvedValue();
  const shelf = vi.spyOn(stats, 'getCharacterBookshelf').mockResolvedValue([{
    character_id: 'c1', session_count: 1, message_count: 1, total_chars: 15, last_played_at: null, tags: ['旧版'],
  }]);
  const pane = mount(Pages, { attachTo: document.body, props: {
    page, covered: false, searchText: '', nested: true, editing: false, book: useVolume(),
    chat: { store } as InstanceType<typeof Pages>['$props']['chat'], input: {} as InstanceType<typeof Pages>['$props']['input'], items: {},
  } });
  return { pane, store, select, shelf, search: pane.get('input.search'), roles: () => pane.findAll('button.person') };
}

it.each(['characters','search'])('%s 对全库按标签和设定查找同名角色，命中标签优先展示，搜索不取整库统计', async page => {
  const records = Array.from({ length: 68 }, (_, i) => character(i));
  records[67].tags = ['松枝', '  松枝', '', '雨', '雪', '蓝羽 Blue'];
  const { pane, roles, search, shelf, select } = catalog(page, records);
  expect(roles()).toHaveLength(40);
  await pane.get('.moreCharacters').trigger('click');
  expect(roles()).toHaveLength(68);
  await search.setValue('  BLUE  ');
  expect(roles()).toHaveLength(1);
  expect(roles()[0].text()).toContain('蓝羽 Blue');
  expect(roles()[0].text().split('松枝')).toHaveLength(2);
  await roles()[0].trigger('click');
  expect(select).toHaveBeenCalledExactlyOnceWith('c67');
  await search.setValue('薄雾 63');
  expect(roles()).toHaveLength(1);
  expect(roles()[0].text()).toContain('薄雾 63');
  await pane.get('[aria-label="清空搜索"]').trigger('click');
  expect(roles()).toHaveLength(40);
  expect(shelf).not.toHaveBeenCalled();
});

it('角色标签可以精确筛选并与搜索叠加，档案改名后不会保留失效筛选', async () => {
  const { pane, roles, search, store } = catalog('characters', [character(2), character(21), character(22)]);
  const tags = pane.get('select[aria-label="按角色标签筛选"]');
  expect(tags.findAll('option').map(b => b.text())).toEqual(['全部标签', '松枝','标签2','标签21','标签22']);
  await tags.setValue('标签2');
  expect(roles()).toHaveLength(1);
  await search.setValue('无结果');
  expect(pane.text()).toContain('没有找到匹配的角色');
  await pane.get('[aria-label="清空搜索"]').trigger('click');
  expect(roles()).toHaveLength(1);
  store.characters[0].tags = ['新标签'];
  await flushPromises();
  expect(roles()).toHaveLength(3);
  expect(tags.text()).toContain('新标签');
});

it('缺少标签字段的旧服务仅在查找角色时回退，统计失败可重试，不递归请求', async () => {
  const c = character(1);
  delete c.tags;
  const { pane, search, roles, shelf } = catalog('search', [c]);
  expect(shelf).not.toHaveBeenCalled();
  shelf.mockRejectedValueOnce(new Error('读取失败'));
  await search.setValue('旧');
  await flushPromises();
  await search.setValue('旧版');
  expect(shelf).toHaveBeenCalledTimes(1);
  expect(pane.get('[role=alert]').text()).toContain('标签');
  await pane.get('[role=alert] button').trigger('click');
  await flushPromises();
  expect(roles()).toHaveLength(1);
  expect(roles()[0].text()).toContain('旧版');
  expect(shelf).toHaveBeenCalledTimes(2);
});

it('本地卡片已有旧版 data_raw.data.tags 或明确空标签时不回退书架', async () => {
  const c = character(1);
  delete c.tags;
  c.data_raw = { data: { tags: [' 蓝羽 ', null, '蓝羽'] } };
  const { roles, shelf, search } = catalog('characters', [c, { ...c, id: 'old', tags: [] }]);
  await search.setValue('蓝羽');
  expect(roles()).toHaveLength(1);
  expect(roles()[0].text().split('蓝羽')).toHaveLength(2);
  expect(shelf).not.toHaveBeenCalled();
});

it('没有角色时说明从哪里导入，空库不请求统计', () => {
  const { pane, shelf } = catalog('characters', []);
  expect(pane.text()).toContain('还没有角色');
  expect(pane.text()).toContain('导入角色卡');
  expect(shelf).not.toHaveBeenCalled();
});


it('标签与服务端相同，去两端空白和完全重复项，保留原顺序与大小写', () => {
  expect(normalizeTags([' a ', 'a', 'A', null, ' ', '湖🌿'])).toEqual(['a','A','湖🌿']);
});
