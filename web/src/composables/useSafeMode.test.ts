// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import {
  enterSafeMode,
  exitSafeMode,
  initSafeModeGuard,
  finishSafeBoot,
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
    for (let i = 0; i < 3; i++) {
      expect(initSafeModeGuard()).toBe(false);
      resetSafeModeForTest(); // 进程中断，没有任何正常离开或首屏完成信号
    }
    expect(initSafeModeGuard()).toBe(true);
    expect(safeModeActive.value).toBe(true);

    const wrapper = mount(SafeModeBanner);
    expect(wrapper.text()).toContain('安全模式已启用');
    expect(wrapper.text()).toContain('备份资料');
    expect(wrapper.text()).toContain('连续');
    await wrapper.get('.safe-toggle').trigger('click');
    expect(wrapper.get('.safe-toggle').attributes('aria-expanded')).toBe('false');
    await wrapper.get('.safe-toggle').trigger('click');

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

  it('正常短启动不计入崩溃，旧版的五秒计数不能影响新版', () => {
    localStorage.setItem('kedai.bootPendingTs', String(Date.now()));
    localStorage.setItem('kedai.bootCrashStreak', '30');
    for (let i = 0; i < 6; i++) {
      expect(initSafeModeGuard()).toBe(false);
      finishSafeBoot();
      expect(localStorage.getItem('kedai.bootAttempt.v2')).toBeNull();
      resetSafeModeForTest();
    }
  });

  it('启动未完成时正常切后台或离开页面也清零，回到前台不重新计数', () => {
    for (let i = 0; i < 6; i++) {
      expect(initSafeModeGuard()).toBe(false);
      if (i % 2) window.dispatchEvent(new Event('pagehide'));
      else {
        const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
        document.dispatchEvent(new Event('visibilitychange'));
        hidden.mockRestore();
        document.dispatchEvent(new Event('visibilitychange'));
      }
      expect(localStorage.getItem('kedai.bootAttempt.v2')).toBeNull();
      resetSafeModeForTest();
    }
  });

  it('只清除当前实例的标记，忽略过期、时钟回拨或损坏的记录', () => {
    const key = 'kedai.bootAttempt.v2';
    for (const value of ['bad', JSON.stringify({at:Date.now()+60000,count:2}),
      JSON.stringify({at:Date.now()-360000,count:2}),JSON.stringify({at:Date.now(),count:-3})]) {
      localStorage.setItem(key,value);
      expect(initSafeModeGuard()).toBe(false);
      expect(initSafeModeGuard()).toBe(false);
      localStorage.setItem(key,'other');
      finishSafeBoot();
      expect(localStorage.getItem(key)).toBe('other');
      resetSafeModeForTest();
    }
  });

  it('手动选择跨重启保留，退出后清除，不触发自动模式', () => {
    initSafeModeGuard();
    enterSafeMode();
    resetSafeModeForTest();
    expect(initSafeModeGuard()).toBe(true);
    expect(localStorage.getItem('kedai.bootAttempt.v2')).toBeNull();
    exitSafeMode();
    resetSafeModeForTest();
    expect(initSafeModeGuard()).toBe(false);
  });
});
