import { paletteId } from '../../theme';
// @vitest-environment happy-dom
import { expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { useAppStore } from '../../store';
import { mountReaderForTest } from '../reader/readerHarness.test-helpers';
import CharacterPersonaTab from './CharacterPersonaTab.vue';

vi.mock('../../api/settings', async original => ({
  ...await original<typeof import('../../api/settings')>(),
  getPromptInject: vi.fn(async () => ({ mode: 'st_preset', active_preset_id: null, st_preset: null })),
}));
vi.mock('../../api/presets', async original => ({
  ...await original<typeof import('../../api/presets')>(),
  listPresets: vi.fn(async () => ({
    presets: [{ id: 'p1', name: '甲预设' }, { id: 'p2', name: '乙预设' }],
    character_bindings: { c1: 'p1' },
  })),
  bindCharacterPreset: vi.fn(async (cid: string, id: string | null) => ({
    character_bindings: id ? { [cid]: id } : {},
  })),
}));
vi.mock('../../api', async original => ({
  ...await original<typeof import('../../api')>(),
  getUserPersona: vi.fn(async () => ({ enabled: false, personas: [] })),
  getActivePresetRegexScripts: vi.fn(async () => []),
}));

it('档案和顶栏双向换绑、切卡返回和解绑保持一致', async () => {
  setActivePinia(createPinia());
  paletteId.value = 'dusk';
  const store = useAppStore();
  store.currentCharacterId = 'c1';
  const { wrapper: top } = await mountReaderForTest();
  const tab = mount(CharacterPersonaTab, { props: { characterId: 'c1', isCurrentCharacter: true } });
  await flushPromises();
  const chip = (text: string) => tab.findAll('.kd-ps-chip').find(b => b.text() === text)!;
  const preset = () => top.get('.topPills [aria-label="角色预设"]');
  expect(preset().text()).toBe('甲预设');
  await chip('乙预设').trigger('click');
  await flushPromises();
  expect(preset().text()).toBe('乙预设');
  store.currentCharacterId = 'c2';
  await flushPromises();
  expect(preset().text()).toBe('预设');
  store.currentCharacterId = 'c1';
  await flushPromises();
  expect(preset().text()).toBe('乙预设');
  await preset().trigger('click');
  await flushPromises();
  await vi.waitFor(() => expect(top.find('.page-preset [data-action="unbind"]').exists()).toBe(true), { timeout: 5000 });
  await top.get('.page-preset [data-action="unbind"]').trigger('click');
  await flushPromises();
  expect(chip('跟随全局预设').classes()).toContain('active');
  top.unmount();
  tab.unmount();
});
