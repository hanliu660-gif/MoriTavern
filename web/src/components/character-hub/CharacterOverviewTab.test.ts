// @vitest-environment happy-dom
import { mount, flushPromises } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import CharacterOverviewTab from './CharacterOverviewTab.vue';
import type { CharacterRecord } from '../../api';

const update = vi.hoisted(() => vi.fn());
vi.mock('../../store', () => ({ useAppStore: () => ({ updateCharacterPrompt: update }) }));
vi.mock('../../composables/useFeedback', () => ({ showToast: vi.fn() }));
const character: CharacterRecord = {
  id: 'c1', name: 'a.json', chara_name: '甲', description: '设定', first_mes: '你好',
  alternate_greetings: ['开场二'], file_path: 'a.json', avatar_path: null, created_at: '',
};
const other = { ...character, id: 'c2', chara_name: '乙', description: '另一个角色' };
const overview = () => mount(CharacterOverviewTab, { props: { character, detail: character, greetingCount: 2 } });

it('角色概览编辑提示词、主开场和备用开场，同一次保存只更新目标角色', async () => {
  const w = overview();
  try {
    await w.get('.kd-ov-meta-row button').trigger('click');
    const [desc, first, alt] = w.findAll('textarea');
    expect(first.element.value).toBe('你好');
    await desc.setValue('新提示词');
    await alt.setValue('  新开场  ');
    await w.get('.kd-ov-edit-ops .primary').trigger('click');
    await flushPromises();
    expect(update).toHaveBeenCalledWith('c1', {
      chara_name: '甲', description: '新提示词', first_mes: '你好', alternate_greetings: ['新开场'],
    });
    expect(w.emitted('updated')).toHaveLength(1);
    expect(w.find('textarea').exists()).toBe(false);
  } finally { w.unmount(); }
});

it('切换档案时旧详情与延迟保存均不得污染正在编辑的角色', async () => {
  let finish!: () => void;
  update.mockReturnValueOnce(new Promise<void>(resolve => { finish = resolve; }));
  const w = overview();
  try {
    await w.get('.kd-ov-meta-row button').trigger('click');
    await w.get('.kd-ov-edit-ops .primary').trigger('click');
    await w.setProps({ character: other });
    await w.get('.kd-ov-meta-row button').trigger('click');
    expect(w.get('textarea').element.value).toBe('另一个角色');
    await w.get('textarea').setValue('未保存的新内容');
    finish();
    await flushPromises();
    expect(w.emitted('updated')).toBeUndefined();
    expect(w.get('textarea').element.value).toBe('未保存的新内容');
    expect(w.get('.kd-ov-edit-ops .primary').attributes('disabled')).toBeUndefined();
  } finally { finish(); w.unmount(); }
});
