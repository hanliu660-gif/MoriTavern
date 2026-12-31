// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import type { AppUpdateStatus, ApplyUpdateResponse } from '../../api/appUpdate';
import type { UpdateCheckResult } from '../../utils/updateChecker';
import UpdatesSection from './UpdatesSection.vue';

const calls = vi.hoisted(() => ({
  android: true,
  read: vi.fn<() => Promise<AppUpdateStatus>>(),
  start: vi.fn<() => Promise<AppUpdateStatus>>(),
  reset: vi.fn<() => Promise<AppUpdateStatus>>(),
  apply: vi.fn<() => Promise<ApplyUpdateResponse>>(),
  restart: vi.fn<() => Promise<boolean>>(),
  check: vi.fn<() => Promise<UpdateCheckResult>>(),
  toast: vi.fn(),
  external: vi.fn(),
  patch: vi.fn(),
  rollback: vi.fn(),
  readPatch: vi.fn(),
}));

vi.mock('../../api/appUpdate', () => ({
  getAppUpdateStatus: calls.read, startAppUpdateDownload: calls.start, resetAppUpdate: calls.reset,
  applyAppUpdate: calls.apply, applyWebPatch: calls.patch, rollbackWebPatch: calls.rollback, getWebPatchStatus: calls.readPatch,
}));
vi.mock('../../api/health', () => ({ health: async () => ({ version: '1.0.0' }) }));
vi.mock('../../platform', () => ({ inTauri: true, get isAndroid() { return calls.android; }, restartApp: calls.restart }));
vi.mock('../../composables/useExternalLinks', () => ({ emitOpenExternal: calls.external }));
vi.mock('../../composables/useFeedback', () => ({ showToast: calls.toast }));
vi.mock('../../utils/updateChecker', () => ({
  OTA_PORTAL_URL: '/portal-local', checkForAppUpdate: calls.check,
  fetchLiveChangelog: async () => ({ items: [], source: 'ota' }), formatFileSize: String, formatVersionLabel: String,
}));

const digest = 'a'.repeat(64);
function task(phase: AppUpdateStatus['phase'], overrides: Partial<AppUpdateStatus> = {}): AppUpdateStatus {
  const active = phase !== 'idle';
  const checked = ['ready', 'applying', 'need_permission', 'restarting'].includes(phase);
  return {
    phase, platform: calls.android ? 'android' : 'windows', can_apply_in_app: true, capability_note: null,
    version: active ? '1.0.1' : null, file_name: active ? (calls.android ? 'unit.apk' : 'unit.zip') : null,
    downloaded_bytes: 0, total_bytes: 100, percent: checked ? 100 : 0, speed_bps: 0,
    expected_sha256: active ? digest : null, verified_sha256: checked ? digest : null,
    message: null, error: null, ...overrides,
  };
}
function deferred<T>() {
  let release: (value: T) => void = () => { throw new Error('没有待完成的模拟操作'); };
  const promise = new Promise<T>(resolve => { release = resolve; });
  return { promise, release };
}
let status: AppUpdateStatus;
let page: VueWrapper;
async function open() {
  page = mount(UpdatesSection, { props: { show: true } });
  await flushPromises();
}
function button(name: RegExp) {
  const found = page.findAll('button').find(b => name.test(b.text()));
  if (!found) throw new Error('找不到按钮 ' + name.source);
  return found;
}
async function click(name: RegExp) {
  await button(name).trigger('click');
  await flushPromises();
}
const download = /应用内下载|下载并校验/;
const install = /打开系统安装确认|检查安装权限|确认覆盖并重启/;
const local = '[aria-label="本机更新任务"]';

describe('版本与更新的本地进度、目标复核和主动安装', () => {
  beforeEach(() => {
    vi.resetAllMocks();
    vi.useFakeTimers();
    calls.android = true;
    status = task('idle');
    calls.read.mockImplementation(async () => status);
    calls.check.mockResolvedValue({
      status: 'update-available', updateKind: 'full', currentVersion: '1.0.0', remoteVersion: '1.0.1',
      file: { name: 'unit.apk', sha256: digest, size: 100, updated_at: 'test', url: '/local-only.apk' }, channel: 'android',
    });
    calls.readPatch.mockResolvedValue({ active: false, base_core: '1.0.0', file_count: 0 });
    calls.start.mockImplementation(async () => (status = task('downloading')));
    calls.reset.mockImplementation(async () => (status = task('idle')));
    calls.restart.mockResolvedValue(true);
    calls.apply.mockResolvedValue({ ok: true, action: 'install_started', message: '已请求系统打开安装确认' });
  });
  afterEach(() => {
    if (page?.exists()) page.unmount();
    vi.useRealTimers();
  });

  it('更新页保留热补丁回退操作，作者和许可只在关于展示', async () => {
    calls.readPatch.mockResolvedValue({ active: true, base_core: '1.0.0', file_count: 1, patch_version: '1.0.0.1' });
    await open();
    expect(button(/恢复内置界面/).exists()).toBe(true);
    expect(page.text()).not.toMatch(/软件许可|源码仓库|新手引导/);
    expect(calls.rollback).not.toHaveBeenCalled();
  });

  it('只在手动下载时提交清单目标，校验完成仍需用户操作，不重复下载', async () => {
    await open();
    expect(calls.check).not.toHaveBeenCalled();
    await click(/^检查更新$/);
    await click(download);
    expect(calls.start).toHaveBeenCalledWith({
      url: '/local-only.apk', expected_sha256: digest, version: '1.0.1', file_name: 'unit.apk',
    });
    status = task('ready');
    await vi.advanceTimersByTimeAsync(1000);
    expect(calls.apply).not.toHaveBeenCalled();
    expect(page.get(local).text()).toContain('unit.apk');
    expect(page.get(local).text()).toContain('1.0.1');
    await click(install);
    expect(calls.apply).toHaveBeenCalledOnce();
    expect(calls.start).toHaveBeenCalledOnce();
    expect(calls.restart).not.toHaveBeenCalled();
  });

  it('离开后才收到开始回执时不再轮询或安装，重开仅显示本机进度', async () => {
    const pending = deferred<AppUpdateStatus>();
    calls.start.mockReturnValueOnce(pending.promise);
    await open();
    await click(/^检查更新$/);
    await click(download);
    page.unmount();
    const count = calls.read.mock.calls.length;
    status = task('ready');
    pending.release(task('downloading'));
    await vi.advanceTimersByTimeAsync(1500);
    expect(calls.read).toHaveBeenCalledTimes(count);
    expect(calls.apply).not.toHaveBeenCalled();
    await open();
    expect(calls.check).toHaveBeenCalledOnce();
    expect(page.get(local).text()).toContain('unit.apk');
    expect(button(install).exists()).toBe(true);
    expect(calls.apply).not.toHaveBeenCalled();
  });

  it('面板隐藏后拒收上一轮迟到的 ready，重新打开读取最新目标', async () => {
    status = task('downloading');
    await open();
    const pending = deferred<AppUpdateStatus>();
    calls.read.mockReturnValueOnce(pending.promise);
    await vi.advanceTimersByTimeAsync(450);
    await page.setProps({ show: false });
    status = task('ready', { file_name: 'current.apk', version: '1.0.2' });
    await page.setProps({ show: true });
    await flushPromises();
    pending.release(task('ready'));
    await flushPromises();
    expect(calls.apply).not.toHaveBeenCalled();
    expect(page.get(local).text()).toContain('current.apk');
    expect(page.text()).not.toContain('unit.apk');
    expect(calls.check).not.toHaveBeenCalled();
  });

  it('用户重新进入时如实标注权限待确认，只有用户再次点击才请求系统安装', async () => {
    status = task('need_permission');
    await open();
    expect(page.text()).not.toContain('已开启权限');
    expect(page.get(local).text()).toContain('允许安装未知应用');
    expect(calls.apply).not.toHaveBeenCalled();
    calls.apply.mockResolvedValueOnce({ ok: true, action: 'need_permission', message: '请先允许安装未知应用' });
    await click(/检查安装权限/);
    expect(calls.toast).toHaveBeenCalledWith(expect.stringContaining('允许安装未知应用'), 'info');
    await click(/检查安装权限/);
    expect(calls.apply).toHaveBeenCalledTimes(2);
    expect(calls.restart).not.toHaveBeenCalled();
  });

  it('确认前另一窗口换包时不安装，展示新的文件并要求重新核对', async () => {
    status = task('ready');
    await open();
    status = task('ready', { file_name: 'other.apk', expected_sha256: 'b'.repeat(64), verified_sha256: 'b'.repeat(64) });
    await click(install);
    expect(calls.apply).not.toHaveBeenCalled();
    expect(page.get(local).text()).toContain('other.apk');
    expect(page.text()).toContain('重新核对');
    await click(install);
    expect(calls.apply).toHaveBeenCalledOnce();
  });

  it('后端报告就绪但校验信息不匹配时不允许安装，能清理重来', async () => {
    status = task('ready', { verified_sha256: 'b'.repeat(64) });
    await open();
    expect(page.get(local).text()).toContain('校验');
    expect(page.text()).not.toContain('校验通过');
    expect(page.findAll('button').some(b => install.test(b.text()) && !b.attributes('disabled'))).toBe(false);
    await click(/清理重来/);
    expect(calls.reset).toHaveBeenCalledOnce();
    expect(page.find(local).exists()).toBe(false);
    expect(calls.apply).not.toHaveBeenCalled();
  });

  it('读取失败不再显示过期进度，重试只读取状态', async () => {
    status = task('downloading');
    await open();
    calls.read.mockRejectedValueOnce(new Error('临时不可用'));
    await vi.advanceTimersByTimeAsync(450);
    expect(page.text()).toContain('本机更新状态');
    status = task('ready');
    await click(/重新读取状态/);
    expect(button(install).exists()).toBe(true);
    expect(calls.check).not.toHaveBeenCalled();
    expect(calls.apply).not.toHaveBeenCalled();
  });

  it.each([
    { ok: false, action: 'install_started', message: '拒绝' },
    { ok: true, action: 'unknown', message: '' },
    { ok: true, action: 'restart', message: '' },
  ])('回执为 $ok 和 $action 时不误报成功、不重启', async result => {
    status = task('ready');
    calls.apply.mockResolvedValueOnce(result);
    await open();
    await click(install);
    await vi.advanceTimersByTimeAsync(700);
    expect(calls.toast).toHaveBeenCalledWith(expect.any(String), 'error');
    expect(calls.toast).not.toHaveBeenCalledWith(expect.anything(), 'success');
    expect(calls.restart).not.toHaveBeenCalled();
  });

  it('确认复核期间离开再返回，迟到的复核不能发起安装', async () => {
    status = task('ready');
    await open();
    const pending = deferred<AppUpdateStatus>();
    calls.read.mockReturnValueOnce(pending.promise);
    await click(install);
    await page.setProps({ show: false });
    await page.setProps({ show: true });
    pending.release(status);
    await flushPromises();
    expect(calls.apply).not.toHaveBeenCalled();
    expect(button(install).exists()).toBe(true);
  });

  it('Windows 覆盖请求已发出但回执晚到时不再自动重启，重开会提示完成切换', async () => {
    calls.android = false;
    status = task('ready');
    const pending = deferred<ApplyUpdateResponse>();
    calls.apply.mockReturnValueOnce(pending.promise);
    await open();
    await click(/确认覆盖并重启/);
    expect(calls.apply).toHaveBeenCalledOnce();
    page.unmount();
    status = task('restarting');
    pending.release({ ok: true, action: 'restart', message: '' });
    await vi.advanceTimersByTimeAsync(1000);
    expect(calls.restart).not.toHaveBeenCalled();
    await open();
    await click(/重启以完成更新/);
    expect(calls.restart).toHaveBeenCalledOnce();
    expect(calls.apply).toHaveBeenCalledOnce();
  });
});
