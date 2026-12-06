// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import CharacterExtractModal from './CharacterExtractModal.vue';
import { useAppStore } from '../../store';
import * as api from '../../api';

vi.mock('../../api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../api')>();
  return {
    ...actual,
    getCharacterExtractCandidates: vi.fn(),
    extractSingleCharacter: vi.fn(),
  };
});

describe('CharacterExtractModal', () => {
  const heavyCard: api.CharacterRecord = {
    id: 'c-rpg',
    name: 'rpg.png',
    chara_name: '某多角色RPG世界',
    description: '多角色世界观简介',
    file_path: 'rpg.png',
    avatar_path: '/avatars/rpg.png',
    created_at: '2026-12-06T08:00:00Z',
  };

  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    const store = useAppStore();
    store.characters = [heavyCard];
    store.loadCharacters = vi.fn().mockResolvedValue(undefined);
    vi.mocked(api.getCharacterExtractCandidates).mockResolvedValue({
      source_name: heavyCard.chara_name,
      candidates: [
        { name: '星宫澪', preview: '温柔坚韧的粉发少女', source_entries: 2, char_len: 320 },
        { name: '莉娅', preview: '冷静护短的红发学姐', source_entries: 1, char_len: 180 },
      ],
    });
    vi.mocked(api.extractSingleCharacter).mockResolvedValue({
      character: {
        id: 'c-mio',
        name: '星宫澪.json',
        chara_name: '星宫澪',
        description: '温柔坚韧的粉发少女，干净独立单人卡',
        file_path: '星宫澪.json',
        avatar_path: '/avatars/mio.png',
        created_at: '2026-12-06T08:05:00Z',
      },
    });
  });

  it('scans candidates, lets user pick one, and extracts a clean standalone character', async () => {
    const wrapper = mount(CharacterExtractModal, {
      props: { character: heavyCard },
      attachTo: document.body,
    });
    await flushPromises();

    expect(api.getCharacterExtractCandidates).toHaveBeenCalledWith('c-rpg');
    expect(document.body.textContent).toContain('星宫澪');
    expect(document.body.textContent).toContain('莉娅');

    const submitBefore = document.body.querySelector<HTMLButtonElement>('.kd-ex-submit');
    expect(submitBefore?.disabled).toBe(true);

    const chips = document.body.querySelectorAll<HTMLButtonElement>('.kd-ex-chip');
    expect(chips.length).toBe(2);
    chips[0].click();
    await flushPromises();

    expect(submitBefore?.disabled).toBe(false);
    submitBefore?.click();
    await flushPromises();

    expect(api.extractSingleCharacter).toHaveBeenCalledWith('c-rpg', {
      target_name: '星宫澪',
      inherit_avatar: true,
    });
    expect(wrapper.emitted('extracted')?.[0]?.[0]).toMatchObject({ id: 'c-mio', chara_name: '星宫澪' });
    wrapper.unmount();
  });
});
