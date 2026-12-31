// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { request, authorizedFetch } from '../../api/client';
import { isTauri } from '@tauri-apps/api/core';
import { downloadBlob, saveBinaryFile } from '../../exportFile';
import { reportExportSuccess } from '../../composables/useExportFeedback';
import LibraryBackup from './LibraryBackup.vue';

vi.mock('../../api/client', () => ({ BASE: '/api', request: vi.fn(), authorizedFetch: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ isTauri: vi.fn() }));
vi.mock('../../exportFile', () => ({ downloadBlob: vi.fn(), saveBinaryFile: vi.fn() }));
vi.mock('../../composables/useExportFeedback', () => ({ reportExportSuccess: vi.fn() }));
vi.mock('../../store', () => ({ useAppStore: () => ({ generating: false }) }));
beforeEach(() => {
  setActivePinia(createPinia());
  vi.resetAllMocks();
  vi.mocked(request).mockResolvedValue({ enabled: false, supported: true, items: [] });
});
describe('整库备份', () => {
  const manualOnly = {
    supported: false, manual_export_supported: true, restore_supported: false, auto_supported: false,
    external_dirs: true, includes_external_dirs: true, items: [],
    restore_reason: '当前资料库不能原位恢复。', auto_reason: '当前目录不支持定时保存。',
  };

  it.each(['Linux', 'Windows'] as const)('%s 官方资料根目录显式仅支持手动导出，标明图片和导入范围', async platform => {
    vi.mocked(request).mockResolvedValueOnce({ ...manualOnly, supported: platform === 'Windows' });
    const view = mount(LibraryBackup);
    try {
      await flushPromises();
      expect(view.text()).toContain('手动');
      expect(view.text()).toContain('outputs/images');
      expect(view.text()).toContain('imports');
      expect(view.text()).toContain(manualOnly.restore_reason);
      expect(view.text()).toContain(manualOnly.auto_reason);
      expect(view.text()).not.toContain('每天在本机保存');
      expect(view.find('.restore').exists()).toBe(false);
      expect(view.find('.toggle-auto').exists()).toBe(false);
      await view.get('.make-backup').trigger('click');
      expect(view.findAll('input')).toHaveLength(2);
      expect(authorizedFetch).not.toHaveBeenCalled();
    } finally { view.unmount(); }
  });

  it('Windows 默认目录仅能手动另存，用户取消后不宣称成功，保存成功需回执', async () => {
    vi.mocked(isTauri).mockReturnValue(true);
    vi.mocked(request).mockResolvedValueOnce({ ...manualOnly, external_dirs: false, includes_external_dirs: false });
    vi.mocked(authorizedFetch).mockImplementation(async () => new Response(new Blob(['MORILIB1'])));
    vi.mocked(saveBinaryFile)
      .mockResolvedValueOnce({ saved: false, locationLabel: '', fileName: '', via: 'dialog' })
      .mockResolvedValueOnce({ saved: true, locationLabel: '资料副本.mori', fileName: '资料副本.mori', via: 'dialog' });
    const view = mount(LibraryBackup);
    try {
      await flushPromises();
      expect(view.text()).not.toContain('outputs/images');
      expect(view.text()).not.toContain('不含外置');
      const submit = async () => {
        await view.get('.make-backup').trigger('click');
        const oneTime = crypto.randomUUID();
        for (const input of view.findAll('input')) await input.setValue(oneTime);
        await view.get('.submit-backup').trigger('click');
        await flushPromises();
      };
      await submit();
      expect(view.text()).toContain('已取消保存');
      expect(view.text()).not.toContain('已发起下载');
      expect(reportExportSuccess).not.toHaveBeenCalled();
      expect(view.find('input').exists()).toBe(false);
      await submit();
      expect(saveBinaryFile).toHaveBeenCalledTimes(2);
      expect(saveBinaryFile).toHaveBeenLastCalledWith(expect.stringMatching(/\.mori$/), expect.anything(), '森屿加密备份', ['mori']);
      expect(downloadBlob).not.toHaveBeenCalled();
      expect(view.text()).toContain('资料副本.mori');
    } finally { view.unmount(); }
  });

  it('Linux 本机传统布局确认支持全部操作；禁用手动后不误开手动入口', async () => {
    vi.mocked(request).mockResolvedValueOnce({
      supported: true, manual_export_supported: true, restore_supported: true, auto_supported: true,
      items: [{ name: 'current.mori', created: 10, bytes: 8 }], enabled: true,
    }).mockResolvedValueOnce({
      supported: true, manual_export_supported: false, restore_supported: true, auto_supported: false,
      manual_export_reason: '当前不能创建副本。', items: [],
    });
    const view = mount(LibraryBackup);
    try {
      await flushPromises();
      expect(view.find('.make-backup').exists()).toBe(true);
      expect(view.find('.restore').exists()).toBe(true);
      expect(view.get('.toggle-auto').attributes('aria-checked')).toBe('true');
      expect(view.find('.saved').exists()).toBe(true);
      await view.setProps({ show: false });
      await view.setProps({ show: true });
      await flushPromises();
      expect(view.find('.make-backup').exists()).toBe(false);
      expect(view.text()).toContain('当前不能创建副本。');
      expect(view.find('.toggle-auto').exists()).toBe(false);
      await view.get('.restore').trigger('click');
      expect(view.get('input[type=file]').attributes('accept')).toBe('.mori');
    } finally { view.unmount(); }
  });

  it('救援模式仅凭手动能力提供编辑器，手动不可用直接交代原因', async () => {
    vi.mocked(request).mockResolvedValueOnce(manualOnly).mockResolvedValueOnce({
      ...manualOnly, manual_export_supported: false, manual_export_reason: '其他布局不能导出。',
    });
    const view = mount(LibraryBackup, { props: { rescue: true } });
    try {
      await flushPromises();
      expect(view.findAll('input')).toHaveLength(2);
      await view.setProps({ show: false });
      await view.setProps({ show: true });
      await flushPromises();
      expect(view.find('input').exists()).toBe(false);
      expect(view.text()).toContain('其他布局不能导出。');
    } finally { view.unmount(); }
  });

  it('安卓默认私库交代包含图片、导入内容以及仅手动保存到下载目录', async () => {
    vi.mocked(request).mockResolvedValueOnce({
      ...manualOnly, native_download: true, external_dirs: false, includes_external_dirs: false,
    });
    const view = mount(LibraryBackup);
    try {
      await flushPromises();
      expect(view.text()).toContain('下载');
      expect(view.text()).toContain('图片');
      expect(view.text()).toContain('导入');
      expect(view.text()).toContain('Linux');
      expect(view.find('.make-backup').exists()).toBe(true);
      expect(view.find('.restore').exists()).toBe(false);
      expect(view.find('.toggle-auto').exists()).toBe(false);
    } finally { view.unmount(); }
  });

  it.each([{}, { supported: false, manual_export_supported: 'true' }])('状态缺失或格式错误不显示虚假的选项，允许重试', async result => {
    vi.mocked(request).mockResolvedValueOnce(result).mockResolvedValueOnce(manualOnly);
    const view = mount(LibraryBackup);
    try {
      await flushPromises();
      expect(view.find('.make-backup,.restore,.toggle-auto').exists()).toBe(false);
      expect(view.text()).toContain('重试');
      await view.get('button').trigger('click');
      await flushPromises();
      expect(view.find('.make-backup').exists()).toBe(true);
    } finally { view.unmount(); }
  });

  it('未确认的 .mori 文件不能展示下载成功', async () => {
    vi.mocked(authorizedFetch).mockResolvedValueOnce(Response.json({ ok: false }));
    const view = mount(LibraryBackup);
    try {
      await flushPromises();
      await view.get('.make-backup').trigger('click');
      const oneTime = crypto.randomUUID();
      for (const input of view.findAll('input')) await input.setValue(oneTime);
      await view.get('.submit-backup').trigger('click');
      await flushPromises();
      expect(downloadBlob).not.toHaveBeenCalled();
      expect(view.get('[role=alert]').text()).toContain('备份文件');
      expect(view.text()).not.toContain('已发起下载');
    } finally { view.unmount(); }
  });

  it('隐藏后重开按最新状态展示，旧状态晚到不再暴露恢复或自动备份入口', async () => {
    let finish = (_: unknown) => {};
    vi.mocked(request).mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }))
      .mockResolvedValueOnce(manualOnly);
    const view = mount(LibraryBackup);
    try {
      await flushPromises();
      expect(view.find('.make-backup,.restore,.toggle-auto').exists()).toBe(false);
      await view.setProps({ show: false });
      await view.setProps({ show: true });
      await flushPromises();
      expect(view.find('.make-backup').exists()).toBe(true);
      finish({ supported: true, items: [] });
      await flushPromises();
      expect(view.find('.restore,.toggle-auto').exists()).toBe(false);
      expect(view.text()).toContain(manualOnly.restore_reason);
    } finally { view.unmount(); }
  });

  it('自动备份开关以服务回执为准，不因 HTTP 成功误认设置已生效', async () => {
    vi.mocked(request).mockResolvedValueOnce({ supported: true, enabled: true, items: [] })
      .mockResolvedValueOnce({ supported: true, enabled: true, items: [] });
    const view = mount(LibraryBackup);
    try {
      await flushPromises();
      await view.get('.toggle-auto').trigger('click');
      await view.get('.submit-backup').trigger('click');
      await flushPromises();
      expect(view.get('[role=alert]').text()).toContain('未能确认自动备份');
      expect(view.text()).not.toContain('已停用自动备份');
    } finally { view.unmount(); }
  });


  const restoreStatus = (mode: 'inline' | 'new_root' | undefined) => ({
    ...manualOnly, restore_supported: true, restore_mode: mode, restore_reason: '',
    native_download: mode === 'inline', auto_supported: false,
  });
  const receipt = (mode?: string, restart = false) => ({
    preview: 'fixture', report: { created: 1, files: 3, characters: 2, sessions: 4, messages: 16 },
    restart, restore_mode: mode,
  });

  async function openRestore(mode?: 'inline' | 'new_root') {
    vi.mocked(request).mockResolvedValueOnce(restoreStatus(mode));
    const view = mount(LibraryBackup);
    await flushPromises();
    await view.get('.restore').trigger('click');
    const input = view.get('input[type=file]');
    async function pick(file: File) {
      Object.defineProperty(input.element, 'files', { configurable: true, value: [file] });
      await input.trigger('change');
      await flushPromises();
    }
    async function send() {
      await view.get('.submit-backup').trigger('click');
      await flushPromises();
    }
    await pick(new File(['MORILIB1file'], '文档.MORI'));
    await view.get('input[autocomplete="new-password"]').setValue(crypto.randomUUID());
    return { view, input, pick, send };
  }

  async function submittedMode(index: number) {
    const data = vi.mocked(authorizedFetch).mock.calls[index][1]?.body;
    if (!(data instanceof Blob)) throw new Error('未收到二进制恢复请求');
    const length = new DataView(await data.slice(0, 4).arrayBuffer()).getUint32(0, true);
    const meta = JSON.parse(await data.slice(4, length + 4).text());
    return { restoreMode: meta.restore_mode, confirm: meta.confirm, preview: meta.preview };
  }

  it.each(['new_root', 'inline', undefined] as const)('%s 模式明确恢复去向，只有预览和主动同意后才按原模式切换', async mode => {
    const { view, input, send } = await openRestore(mode);
    try {
      expect(view.find('.toggle-auto').exists()).toBe(false);
      expect(input.attributes('accept')).toBe(mode === 'inline' ? undefined : '.mori');
      expect(view.text()).toContain(mode === 'new_root' ? '新建资料库' : '当前资料库');
      if (mode === 'new_root') {
        expect(view.text()).toContain('原路径');
        expect(view.text()).toContain('旧库的插件不会迁入');
      }
      expect(view.text()).toContain('不会安装备份中的网页和扩展');
      vi.mocked(authorizedFetch)
        .mockResolvedValueOnce(Response.json(receipt(mode)))
        .mockResolvedValueOnce(Response.json(receipt(mode, true)));
      await send();
      expect(view.get('.review').text()).toContain('16 条消息');
      expect(view.get('.review').text()).toContain('确认后暂停写入');
      expect(view.get('.submit-backup').attributes('disabled')).toBeDefined();
      expect((await submittedMode(0)).confirm).toBe(false);
      await view.get('.trust input').setValue(true);
      await send();
      expect(authorizedFetch).toHaveBeenCalledTimes(2);
      expect(await submittedMode(1)).toEqual({ restoreMode: mode, confirm: true, preview: 'fixture' });
      const result = view.get('.success').text();
      expect(result).toContain('重启');
      expect(result).toContain('已暂停写入');
      expect(result).toContain(mode === 'new_root' ? '新资料库' : '原资料');
      if (mode === 'new_root') expect(result).not.toContain('回退目录');
      if (mode === 'inline') expect(result).toContain('应用');
    } finally { view.unmount(); }
  });

  it('安卓无后缀、空文件、非备份或超限时可重新选择，不发送恢复请求', async () => {
    const { view, pick, send } = await openRestore('inline');
    try {
      const large = new File(['MORILIB1'], 'large.mori');
      Object.defineProperty(large, 'size', { value: 512 * 1024 * 1024 + 1 });
      for (const file of [new File(['MORILIB1'], '未知文件'), new File([], 'empty.mori'), large]) {
        await pick(file);
        expect(view.get('[role=alert]').text()).toContain('重新选择');
        expect(view.get('.submit-backup').attributes('disabled')).toBeDefined();
      }
      await pick(new File(['not-mori'], 'invalid.mori'));
      await send();
      expect(view.get('[role=alert]').text()).toContain('备份文件');
      expect(authorizedFetch).not.toHaveBeenCalled();
    } finally { view.unmount(); }
  });

  it.each(['inline', undefined, 'unknown'])('新建资料库收到 %s 的不符预览时不得同意', async actual => {
    const { view, send } = await openRestore('new_root');
    try {
      vi.mocked(authorizedFetch).mockResolvedValueOnce(Response.json(receipt(actual)));
      await send();
      expect(view.find('.review').exists()).toBe(false);
      expect(view.get('[role=alert]').text()).toContain('恢复方式');
      expect(authorizedFetch).toHaveBeenCalledTimes(1);
    } finally { view.unmount(); }
  });

  it('确认后回执方式或预览标识不符，提醒核对恢复状态，不宣称恢复已就绪', async () => {
    for (const wrong of [receipt('inline', true), { ...receipt('new_root', true), preview: 'other' }, receipt('new_root')]) {
      const { view, send } = await openRestore('new_root');
      try {
        vi.mocked(authorizedFetch).mockResolvedValueOnce(Response.json(receipt('new_root')))
          .mockResolvedValueOnce(Response.json(wrong));
        await send();
        await view.get('.trust input').setValue(true);
        await send();
        expect(view.find('.success').exists()).toBe(false);
        expect(view.find('.review').exists()).toBe(false);
        expect(view.get('[role=alert]').text()).toContain('核对');
      } finally { view.unmount(); }
    }
  });
  it('恢复前说明程序补丁与资料分离，分目录布局明确说明要求', async () => {
    const view = mount(LibraryBackup, { props: { show: true } });
    await flushPromises();
    expect(view.text()).toContain('备份不含程序补丁');
    expect(view.text()).toContain('跳过旧备份中的补丁');
    view.unmount();
    vi.mocked(request).mockResolvedValueOnce({ supported: false });
    const unavailable = mount(LibraryBackup, { props: { show: true } });
    await flushPromises();
    expect(unavailable.text()).toContain('图片和导入目录');
    unavailable.unmount();
  });
  it('关闭期间不读取目录；展示状态不触发自动备份', async () => {
    const w = mount(LibraryBackup, { props: { show: false } });
    expect(request).not.toHaveBeenCalled();
    await w.setProps({ show: true });
    await flushPromises();
    expect(request).toHaveBeenCalledExactlyOnceWith('/library/status');
    expect(authorizedFetch).not.toHaveBeenCalled();
    expect(w.text()).toContain('已关闭');
    w.unmount();
  });
  it('口令不一致时阻止下载，成功后移除口令', async () => {
    const w = mount(LibraryBackup);
    await flushPromises();
    await w.get('.make-backup').trigger('click');
    const [first, second] = w.findAll('input[type="password"]');
    await first.setValue('example passphrase');
    await second.setValue('another passphrase');
    expect(w.get('.submit-backup').attributes('disabled')).toBeDefined();
    await second.setValue('example passphrase');
    vi.mocked(authorizedFetch).mockResolvedValue(new Response(new Blob(['MORILIB1'])));
    await w.get('.submit-backup').trigger('click');
    await flushPromises();
    expect(downloadBlob).toHaveBeenCalledOnce();
    expect(w.find('input[type="password"]').exists()).toBe(false);
    w.unmount();
  });
  it('关闭面板会丢弃已输入口令，不开启定时任务', async () => {
    const w = mount(LibraryBackup);
    await flushPromises();
    await w.get('.toggle-auto').trigger('click');
    await w.get('input[type="password"]').setValue('example passphrase');
    await w.setProps({ show: false });
    expect(w.find('input[type="password"]').exists()).toBe(false);
    expect(request).toHaveBeenCalledOnce();
    w.unmount();
  });

  it('安卓救援入口直接调用备份中心，写入失败可重试，确认保存后才显示实际位置', async () => {
    vi.mocked(request).mockResolvedValue({ supported:true, native_download:true, external_dirs:true, items:[] });
    const w = mount(LibraryBackup, { props:{ rescue:true } });
    await flushPromises();
    expect(w.text()).toContain('Linux');
    expect(w.text()).toContain('外置');
    expect(w.find('.toggle-auto').exists()).toBe(false);
    expect(w.find('.restore').exists()).toBe(false);
    const value = crypto.randomUUID();
    for (const input of w.findAll('input[type="password"]')) await input.setValue(value);
    vi.mocked(authorizedFetch).mockResolvedValueOnce(Response.json({error:'下载目录不可写'}, {status:400}));
    const save = () => w.get('.submit-backup').trigger('click');
    await save();
    await flushPromises();
    expect(w.get('[role=alert]').text()).toContain('下载目录不可写');
    expect(w.get('.submit-backup').text()).toContain('重试');
    const [url,init] = vi.mocked(authorizedFetch).mock.calls[0];
    expect(url).toBe('/api/library/export');
    expect(init?.method).toBe('POST');
    expect(JSON.parse(String(init?.body)).destination).toBe('downloads');
    expect(JSON.parse(String(init?.body)).pass === value).toBe(true);
    vi.mocked(authorizedFetch).mockResolvedValueOnce(Response.json({ok:true}));
    await save();
    await flushPromises();
    expect(w.get('[role=alert]').text()).toContain('保存');
    vi.mocked(authorizedFetch).mockResolvedValueOnce(Response.json({ok:true,location:'下载/MoriTavern/森屿.mori',file_name:'森屿.mori'}));
    await Promise.all([save(),save()]);
    await flushPromises();
    expect(authorizedFetch).toHaveBeenCalledTimes(3);
    expect(downloadBlob).not.toHaveBeenCalled();
    expect(w.get('[role=status]').text()).toContain('下载/MoriTavern/森屿.mori');
    expect(w.find('input').exists()).toBe(false);
    w.unmount();
  });

  it('保存期间离开设置，安卓回执仍通过统一导出提示显示一次', async () => {
    vi.mocked(request).mockResolvedValue({ supported:true, native_download:true, items:[] });
    const w = mount(LibraryBackup);
    await flushPromises();
    await w.get('.make-backup').trigger('click');
    const value = crypto.randomUUID();
    for (const input of w.findAll('input[type="password"]')) await input.setValue(value);
    let finish!: (res: Response) => void;
    vi.mocked(authorizedFetch).mockReturnValue(new Promise(resolve => { finish = resolve; }));
    await w.get('.submit-backup').trigger('click');
    await w.setProps({ show:false });
    finish(Response.json({ok:true,location:'下载/MoriTavern/森屿.mori',file_name:'森屿.mori'}));
    await flushPromises();
    expect(reportExportSuccess).toHaveBeenCalledExactlyOnceWith({
      saved:true,via:'downloads',fileName:'森屿.mori',locationLabel:'下载/MoriTavern/森屿.mori',
    },'加密备份已保存');
    w.unmount();
  });
});
