// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import PhoneSimModal from './PhoneSimModal.vue';
import { useAppStore } from '../store';
import * as api from '../api/phase4';

vi.mock('../api/phase4', () => ({
  getSessionPhoneData: vi.fn(),
  getSessionGroupChat: vi.fn(),
  savePhoneSimConfig: vi.fn(),
  generatePhoneMoment: vi.fn(),
  togglePhoneMomentLike: vi.fn(),
  commentPhoneMoment: vi.fn(),
  generatePhoneDiary: vi.fn(),
  generatePhoneTheater: vi.fn(),
  deletePhoneItem: vi.fn(),
}));

vi.mock('../api/settings', () => ({
  getSettings: vi.fn(() => Promise.resolve({ connections: [] })),
}));

describe('PhoneSimModal', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    const store = useAppStore();
    store.currentCharacterId = 'c1';
    store.currentSessionId = 's1';
    vi.mocked(api.getSessionGroupChat).mockResolvedValue({ group: null, members: [] });
    const baseData: api.SessionPhoneData = {
      moments: [
        {
          id: 'm1',
          author_name: '林雾',
          content: '雨停了，窗台上的栀子花刚刚散开。',
          mood: '微醺',
          location: '旧馆露台',
          created_at: '2026-12-06T01:00:00Z',
          liked_by_user: false,
          likes: ['苏棠'],
          comments: [],
        },
      ],
      diaries: [
        {
          id: 'd1',
          author_name: '林雾',
          title: '不想被发现的小心思',
          content: '今天她笑起来的时候，我差点把茶杯拿反了。',
          mood: '心动',
          created_at: '2026-12-06T01:05:00Z',
        },
      ],
      theaters: [
        {
          id: 't1',
          title: '雨夜独处',
          theme: '雨夜独处',
          content: '屋檐滴答作响，灯影晃在两个人的手背上。',
          created_at: '2026-12-06T01:10:00Z',
        },
      ],
    };
    vi.mocked(api.getSessionPhoneData).mockResolvedValue({
      config: {
        enabled: true,
        connection_id: '',
        model_override: '',
        inject_moments_into_chat: false,
      },
      data: baseData,
    });
    vi.mocked(api.togglePhoneMomentLike).mockResolvedValue({
      ...baseData,
      moments: [
        {
          ...baseData.moments[0],
          liked_by_user: true,
          likes: ['苏棠', '我'],
        },
      ],
    });
  });

  it('renders moments, likes a post, and switches to diary and theater tabs', async () => {
    const wrapper = mount(PhoneSimModal);
    await flushPromises();

    expect(wrapper.text()).toContain('剧情小手机');
    expect(wrapper.text()).toContain('雨停了，窗台上的栀子花刚刚散开。');

    const likeBtn = wrapper.findAll('button').find((b) => b.text().includes('赞'));
    if (!likeBtn) throw new Error('missing like button');
    await likeBtn.trigger('click');
    await flushPromises();
    expect(api.togglePhoneMomentLike).toHaveBeenCalledWith('s1', 'm1');

    const tabs = wrapper.findAll('.kd-ph-tab');
    await tabs[1].trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('不想被发现的小心思');

    await tabs[2].trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('屋檐滴答作响');
  });
});
