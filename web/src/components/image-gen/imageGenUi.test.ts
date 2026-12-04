// @vitest-environment jsdom
import { describe, it, expect, beforeEach, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import MessageIllustCard from './MessageIllustCard.vue';
import ImageLightbox from './ImageLightbox.vue';
import SelectionIllustPill from './SelectionIllustPill.vue';
import ImageGalleryModal from './ImageGalleryModal.vue';
import ImageInpaintModal from './ImageInpaintModal.vue';
import ImageGenSection from '../settings/ImageGenSection.vue';
import ImageGenStyleTab from '../settings/ImageGenStyleTab.vue';
import ImageGenGeekTab from '../settings/ImageGenGeekTab.vue';
import { useImageGenStore } from '../../stores/imageGen';
import * as imageGenApi from '../../api/imageGen';
import { useChatImageGen } from '../../composables/useChatImageGen';

describe('全栈生图 UI 组件与 Store 测试', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.restoreAllMocks();
  });

  it('MessageIllustCard 严格按 swipe_index 过滤并支持隐私模糊切换', () => {
    const imgStore = useImageGenStore();
    imgStore.privacyBlur = true;

    const slots: imageGenApi.GeneratedImageSlot[] = [
      {
        slot_id: 'slot-0',
        swipe_index: 0,
        position: 'inline',
        active_index: 0,
        items: [
          {
            id: 'img-a.png',
            mime: 'image/png',
            width: 832,
            height: 1216,
            aspect: '2:3',
            prompt: 'moonlit window',
            negative_prompt: '',
            caption: '月夜窗边',
            provider: 'OpenAI',
            model: 'gpt-image-1',
            seed: 42,
            elapsed_ms: 950,
            created_at: '2026-12-05T00:00:00Z',
          },
        ],
      },
      {
        slot_id: 'slot-1',
        swipe_index: 1,
        position: 'inline',
        active_index: 0,
        items: [
          {
            id: 'img-b.png',
            mime: 'image/png',
            width: 1024,
            height: 1024,
            aspect: '1:1',
            prompt: 'branch 2',
            negative_prompt: '',
            caption: '另一分支',
            provider: 'OpenAI',
            model: 'gpt-image-1',
            seed: 99,
            elapsed_ms: 800,
            created_at: '2026-12-05T00:00:00Z',
          },
        ],
      },
    ];

    const w = mount(MessageIllustCard, {
      props: { sessionId: 's1', messageId: 10, slots, swipeIndex: 0 },
    });
    expect(w.findAll('figure.kd-illust-frame')).toHaveLength(1);
    expect(w.text()).toContain('月夜窗边');
    expect(w.text()).not.toContain('另一分支');
    expect(w.find('.kd-illust-frame').classes()).toContain('is-blurred');
  });

  it('Store 管理灯箱、Inpaint 与隐私模糊开关', () => {
    const imgStore = useImageGenStore();
    expect(imgStore.privacyBlur).toBe(false);
    imgStore.togglePrivacyBlur();
    expect(imgStore.privacyBlur).toBe(true);

    imgStore.openLightbox({ sessionId: 's1', messageId: 1, slotId: 'slot-1', itemIndex: 0 });
    expect(imgStore.lightbox?.slotId).toBe('slot-1');
    imgStore.closeLightbox();
    expect(imgStore.lightbox).toBeNull();
  });

  it('确认全部懒加载生图组件与 API 客户端模块导出完备', () => {
    expect(ImageLightbox).toBeTruthy();
    expect(SelectionIllustPill).toBeTruthy();
    expect(ImageGalleryModal).toBeTruthy();
    expect(ImageInpaintModal).toBeTruthy();
    expect(ImageGenSection).toBeTruthy();
    expect(ImageGenStyleTab).toBeTruthy();
    expect(ImageGenGeekTab).toBeTruthy();
    expect(typeof imageGenApi.getImageGenConfig).toBe('function');
    expect(typeof imageGenApi.inpaintImageSlot).toBe('function');
    expect(typeof imageGenApi.absorbImageStyle).toBe('function');
    expect(typeof imageGenApi.fetchDefaultImageStyles).toBe('function');
    expect(typeof useChatImageGen).toBe('function');
  });
});
