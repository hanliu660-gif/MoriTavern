// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest';

const h = vi.hoisted(() => ({
  tauri: false,
  androidTauri: false,
  saveDialogPath: 'C:\\Users\\demo\\Exports\\矢车菊.png' as string | null,
  writeTextCalls: [] as Array<[string, string]>,
  writeBinCalls: [] as Array<[string, Uint8Array]>,
  emitted: [] as Array<[string, unknown]>,
}));

vi.mock('@tauri-apps/api/core', () => ({
  isTauri: () => h.tauri,
}));

vi.mock('./platform', () => ({
  get isAndroidTauri() {
    return h.androidTauri;
  },
}));

vi.mock('@tauri-apps/plugin-dialog', () => ({
  save: vi.fn(async () => h.saveDialogPath),
}));

vi.mock('@tauri-apps/plugin-fs', () => ({
  writeTextFile: vi.fn(async (path: string, content: string) => {
    h.writeTextCalls.push([path, content]);
  }),
  writeFile: vi.fn(async (path: string, bytes: Uint8Array) => {
    h.writeBinCalls.push([path, bytes]);
  }),
}));

vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(async (event: string, payload: unknown) => {
    h.emitted.push([event, payload]);
  }),
}));

import {
  extractFileBasename,
  formatExportLocation,
  inferFileType,
  revealExportedFile,
  sanitizeExportFileName,
  saveBinaryFile,
  saveExportFile,
  saveJsonlFile,
} from './exportFile';
import { parseContentDispositionFilename } from './api/stMigrate';
import { reportExportSuccess } from './composables/useExportFeedback';
import { resetFeedbackState, useFeedbackState } from './composables/useFeedback';
import { resetApiTokenForTest } from './api/client';

describe('exportFile 统一导出核心', () => {
  beforeEach(() => {
    h.tauri = false;
    h.androidTauri = false;
    h.saveDialogPath = 'C:\\Users\\demo\\Exports\\矢车菊.png';
    h.writeTextCalls.length = 0;
    h.writeBinCalls.length = 0;
    h.emitted.length = 0;
    resetFeedbackState();
    resetApiTokenForTest();
    vi.restoreAllMocks();
  });

  it('sanitizeExportFileName 保留中文并清洗非法路径字符', () => {
    expect(sanitizeExportFileName('矢车菊:堕落/记*?.png')).toBe('矢车菊_堕落_记__.png');
    expect(sanitizeExportFileName('///...   ', 'fallback.json')).toBe('fallback.json');
    expect(extractFileBasename('C:\\Users\\demo\\a\\角色.json', 'x.json')).toBe('角色.json');
    expect(extractFileBasename('下载/MoriTavern/foo.jsonl', 'x')).toBe('foo.jsonl');
  });

  it('inferFileType 与 parseContentDispositionFilename 正确识别格式与 RFC 5987 中文名', () => {
    expect(inferFileType('chat.jsonl').extensions).toEqual(['jsonl']);
    expect(inferFileType('chat.jsonl').mimeType).toBe('application/x-ndjson');
    expect(inferFileType('card.png').mimeType).toBe('image/png');

    const res = new Response('', {
      headers: {
        'Content-Disposition': `attachment; filename="export.png"; filename*=UTF-8''${encodeURIComponent('矢车菊堕落记.png')}`,
      },
    });
    expect(parseContentDispositionFilename(res, 'fallback.png')).toBe('矢车菊堕落记.png');
  });

  it('桌面 Tauri 文本与二进制导出返回真实路径，并在 Toast 附带「打开所在目录」按钮', async () => {
    h.tauri = true;
    h.saveDialogPath = 'D:\\Backups\\酒馆记录.jsonl';

    const res = await saveJsonlFile('chat.jsonl', '{"mes":"hi"}\n');
    expect(res.saved).toBe(true);
    expect(res.via).toBe('dialog');
    expect(res.path).toBe('D:\\Backups\\酒馆记录.jsonl');
    expect(res.fileName).toBe('酒馆记录.jsonl');
    expect(h.writeTextCalls).toEqual([['D:\\Backups\\酒馆记录.jsonl', '{"mes":"hi"}\n']]);
    expect(formatExportLocation(res)).toBe('保存位置：D:\\Backups\\酒馆记录.jsonl');

    const inline = reportExportSuccess(res, '已导出酒馆 .jsonl');
    expect(inline).toContain('D:\\Backups\\酒馆记录.jsonl');
    const { toasts } = useFeedbackState();
    expect(toasts.value).toHaveLength(1);
    expect(toasts.value[0].action?.label).toBe('打开所在目录');
    await toasts.value[0].action?.onClick();
    expect(h.emitted).toEqual([['kedai://reveal-file', { path: 'D:\\Backups\\酒馆记录.jsonl' }]]);

    // 二进制 PNG 走 plugin-fs writeFile
    h.saveDialogPath = 'D:\\Cards\\矢车菊.png';
    const pngBytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47]);
    const binRes = await saveBinaryFile('矢车菊.png', pngBytes, 'PNG 图片', ['png'], 'image/png');
    expect(binRes.saved).toBe(true);
    expect(binRes.path).toBe('D:\\Cards\\矢车菊.png');
    expect(h.writeBinCalls).toHaveLength(1);
    expect(Array.from(h.writeBinCalls[0][1])).toEqual([0x89, 0x50, 0x4e, 0x47]);
  });

  it('桌面 Tauri 用户取消保存对话框时返回 saved=false 且不写入', async () => {
    h.tauri = true;
    h.saveDialogPath = null;
    const res = await saveExportFile('a.json', '{}');
    expect(res.saved).toBe(false);
    expect(h.writeTextCalls).toHaveLength(0);
    expect(reportExportSuccess(res, '不应弹出')).toBe('');
    expect(useFeedbackState().toasts.value).toHaveLength(0);
  });

  it('Android Tauri 走 /api/export/native-save 回传真实下载目录，服务端报错时显式抛错不吞异常', async () => {
    h.tauri = true;
    h.androidTauri = true;

    const fetchSpy = vi.spyOn(globalThis, 'fetch');
    fetchSpy
      .mockResolvedValueOnce(new Response(JSON.stringify({ token: 'tok' }), { status: 200 }))
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({
            ok: true,
            file_name: '矢车菊.png',
            location: '下载/MoriTavern/矢车菊.png',
            mode: 'downloads',
          }),
          { status: 200 },
        ),
      );

    const res = await saveBinaryFile(
      '矢车菊.png',
      new Uint8Array([1, 2, 3]),
      'PNG 图片',
      ['png'],
      'image/png',
    );
    expect(res.saved).toBe(true);
    expect(res.via).toBe('downloads');
    expect(res.locationLabel).toBe('下载/MoriTavern/矢车菊.png');
    expect(await revealExportedFile('/any')).toBe(false);

    // 后端报错必须抛出（绝不假装成功）
    fetchSpy.mockResolvedValueOnce(
      new Response(JSON.stringify({ error: '系统下载目录不可写' }), { status: 500 }),
    );
    await expect(saveExportFile('bad.json', '{}')).rejects.toThrow('系统下载目录不可写');
    for (const receipt of [
      {},
      { ok: true, file_name: 'a.json', location: '', mode: 'downloads' },
      { ok: false, file_name: 'a.json', location: '下载/MoriTavern/a.json', mode: 'downloads' },
      { ok: true, file_name: 'a.json', location: '下载/MoriTavern/b.json', mode: 'downloads' },
    ]) {
      fetchSpy.mockResolvedValueOnce(new Response(JSON.stringify(receipt), { status: 200 }));
      await expect(saveExportFile('a.json', '{}')).rejects.toThrow('回执');
    }
  });
});
