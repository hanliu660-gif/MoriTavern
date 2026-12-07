// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from 'vitest';
import { mount } from '@vue/test-utils';
import {
  enterSafeMode,
  exitSafeMode,
  initSafeModeGuard,
  resetSafeModeForTest,
  safeModeActive,
} from './useSafeMode';
import SafeModeBanner from '../components/SafeModeBanner.vue';

describe('useSafeMode & SafeModeBanner', () => {
  beforeEach(() => {
    localStorage.clear();
    resetSafeModeForTest();
  });

  it('auto-activates safe mode after 3 consecutive interrupted boots and lets user exit cleanly', async () => {
    localStorage.setItem('kedai.bootPendingTs', String(Date.now() - 1000));
    localStorage.setItem('kedai.bootCrashStreak', '2');
    expect(initSafeModeGuard()).toBe(true);
    expect(safeModeActive.value).toBe(true);

    const wrapper = mount(SafeModeBanner);
    expect(wrapper.text()).toContain('安全模式已启用');
    expect(wrapper.text()).toContain('一键整库抢救备份');

    const exitBtn = wrapper.findAll('button').find((b) => b.text().includes('退出安全模式'));
    expect(exitBtn).toBeDefined();
    if (!exitBtn) return;
    await exitBtn.trigger('click');
    expect(safeModeActive.value).toBe(false);
    wrapper.unmount();
  });

  it('supports manual enterSafeMode toggle', () => {
    enterSafeMode();
    expect(safeModeActive.value).toBe(true);
    expect(localStorage.getItem('kedai.safeMode')).toBe('1');
    exitSafeMode();
    expect(safeModeActive.value).toBe(false);
  });
});
