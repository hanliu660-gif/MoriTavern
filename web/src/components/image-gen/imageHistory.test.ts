// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { useAppStore } from '../../store';
import * as client from '../../api/client';
import * as imageApi from '../../api/imageGen';
import { imageGenFixture } from '../../api/imageGen.test-helpers';
import ImageGalleryModal from './ImageGalleryModal.vue';

const label = '本地历史图片（可能含附件）';
function button(w: VueWrapper, name: string) {
  const node = w.findAll('button').find(b => b.text() === name);
  if (!node) throw new Error('缺少入口 ' + name);
  return node;
}
async function click(w: VueWrapper, name: string) {
  await button(w, name).trigger('click');
  await flushPromises();
}
function requestQuery(url: string) {
  return Object.fromEntries(new URLSearchParams(url.split('?')[1]));
}
function response(id: string, history = false, total = 1) {
  return Response.json({
    total, ...(history ? { local_history: true } : {}),
    items: [{
      session_id: '', character_id: '', message_id: 0, slot_id: '', swipe_index: 0,
      session_title: history ? '本地历史图片' : '图库归档',
      character_name: history ? '本地历史图片' : '作品',
      item: { id, caption: history ? '未分类图片' : '生成插画' },
    }],
  });
}

describe('画廊中的本地历史图片', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    const store = useAppStore();
    store.currentSessionId = 's';
    store.currentCharacterId = 'a';
    vi.spyOn(imageApi, 'getImageGenConfig').mockResolvedValue(imageGenFixture());
    vi.spyOn(client, 'authorizedFetch').mockImplementation(async url => {
      const query = requestQuery(String(url));
      return query.local_history
        ? response('history-' + query.offset + '.png', true, 49)
        : response('art.png');
    });
  });
  afterEach(() => vi.restoreAllMocks());

  it('首次渲染直接显示加载，失败可重试，只发一次首发和一次重试', async () => {
    const gallery = vi.spyOn(imageApi, 'fetchImageGallery').mockRejectedValueOnce(new Error('暂时不可用'));
    const w = mount(ImageGalleryModal);
    try {
      expect(w.get('.kd-gal-empty').text()).toContain('正在加载图片');
      expect(w.text()).not.toContain('还没有生成过插画');
      expect(gallery).toHaveBeenCalledOnce();
      await flushPromises();
      expect(w.get('.kd-gal-empty').text()).toContain('无法加载');
      expect(gallery).toHaveBeenCalledOnce();
      await click(w, '重新加载');
      expect(gallery).toHaveBeenCalledTimes(2);
      expect(gallery.mock.calls[1][0]).toEqual(gallery.mock.calls[0][0]);
      expect(w.findAll('.kd-gal-card')).toHaveLength(1);
      expect(w.find('.kd-gal-empty').exists()).toBe(false);
    } finally {
      w.unmount();
    }
  });

  it('默认不取可能含附件的图片。主动进入、翻页、预览、返回作品，再打开仍在普通画廊', async () => {
    const calls = vi.mocked(client.authorizedFetch).mock.calls;
    const latest = () => requestQuery(String(calls.at(-1)?.[0]));
    const w = mount(ImageGalleryModal);
    try {
      await flushPromises();
      expect(calls).toHaveLength(1);
      expect(latest()).toEqual({ session_id: 's', limit: '240' });
      await click(w, '全部作品');
      await w.get('[aria-label="分级筛选"]').setValue('sfw');
      await flushPromises();
      expect(latest()).toEqual({ rating: 'sfw', limit: '240' });
      await click(w, label);
      expect(latest()).toEqual({ local_history: 'true', limit: '48', offset: '0' });
      expect(button(w, label).attributes('aria-pressed')).toBe('true');
      expect(w.find('[aria-label="分级筛选"]').exists()).toBe(false);
      expect(w.text()).not.toContain('导出图文集');
      expect(w.text()).toContain('49');
      expect(button(w, '上一页').attributes('disabled')).toBeDefined();
      expect(w.get('.kd-gal-img').attributes('src')).toContain('history-0.png');
      await click(w, '下一页');
      expect(latest()).toEqual({ local_history: 'true', limit: '48', offset: '48' });
      expect(button(w, '下一页').attributes('disabled')).toBeDefined();
      expect(w.get('.kd-gal-img').attributes('src')).toContain('history-48.png');
      await click(w, '上一页');
      expect(latest().offset).toBe('0');
      await w.get('.kd-gal-thumb').trigger('click');
      expect(w.find('.kd-gal-preview-img').exists()).toBe(true);
      await click(w, '当前角色');
      expect(w.find('.kd-gal-preview-img').exists()).toBe(false);
      expect(latest()).toEqual({ rating: 'sfw', character_id: 'a', limit: '240' });
      expect(w.get('.kd-gal-img').attributes('src')).toContain('art.png');
      await click(w, label);
    } finally {
      w.unmount();
    }
    const fresh = mount(ImageGalleryModal);
    try {
      await flushPromises();
      expect(latest()).toEqual({ session_id: 's', limit: '240' });
      expect(fresh.get('.kd-gal-img').attributes('src')).toContain('art.png');
    } finally {
      fresh.unmount();
    }
  });

  it.each(['history', 'works'])('切换时立即清空，迟到的 %s 回执不得替换新页', async old => {
    const w = mount(ImageGalleryModal);
    try {
      await flushPromises();
      let finish = (_: Response) => {};
      vi.mocked(client.authorizedFetch).mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
      await click(w, old === 'history' ? label : '全部作品');
      expect(w.find('.kd-gal-img').exists()).toBe(false);
      await click(w, old === 'history' ? '全部作品' : label);
      finish(response('late.png', old === 'history'));
      await flushPromises();
      expect(w.get('.kd-gal-img').attributes('src')).toContain(old === 'history' ? 'art.png' : 'history-0.png');
    } finally {
      w.unmount();
    }
  });

  it('旧服务未识别历史范围、请求失败、回执缺失时均清空旧结果，并支持就地重试', async () => {
    const w = mount(ImageGalleryModal);
    try {
      await flushPromises();
      const send = vi.mocked(client.authorizedFetch);
      send.mockResolvedValueOnce(response('wrong.png'))
        .mockRejectedValueOnce(new Error('失败'))
        .mockResolvedValueOnce(Response.json({ local_history: true }));
      await click(w, label);
      for (let i = 0; i < 3; ++i) {
        expect(w.find('.kd-gal-img').exists()).toBe(false);
        await click(w, '重新加载');
      }
      expect(w.get('.kd-gal-img').attributes('src')).toContain('history-0.png');
      send.mockResolvedValueOnce(response('unsolicited.png', true));
      await click(w, '全部作品');
      expect(w.find('.kd-gal-img').exists()).toBe(false);
    } finally {
      w.unmount();
    }
  });
});
