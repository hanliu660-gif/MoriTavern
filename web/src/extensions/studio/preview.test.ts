import { expect, it } from 'vitest';
import { blankProject, readManifest } from './files';
import { makePreview, previewRequest } from './preview';
import type { RunResult } from '../contract';

it('仅组装模拟输入，弹窗与操作提案留在预览，拒收真实结果代次', () => {
  const project = blankProject();
  const manifest = readManifest(project.files);
  const response: RunResult = {
    revision: 'preview', elapsedMs: 2, storage: { steps: 3 }, subscriptions: ['message'],
    view: { panels: [], buttons: [], shortcuts: [] },
    actions: [
      { type: 'ui.dialog', panel: { id: 'ask', title: '预览', text: '<b>普通文字</b>', buttons: [{ id: 'a', label: '继续' }] } },
      { type: 'chat.draft', text: '不能进入真实会话' },
    ],
    logs: [{ level: 'info', text: '本地' }],
  };
  const shown = makePreview(project.files, manifest, response);
  expect(shown.item.view.panels[0].text).toBe('<b>普通文字</b>');
  expect(response.view.panels).toEqual([]);
  expect(shown.actions.map(a => a.type)).toEqual(['chat.draft']);
  const req = previewRequest(project.files, { type: 'action', id: 'a' }, { dark: true, mobile: true }, shown);
  expect(req).toEqual({
    files: project.files, event: { type: 'action', id: 'a' }, appearance: { dark: true, mobile: true },
    storage: { steps: 3 },
  });
  expect(() => previewRequest(project.files, { type: 'action', id: 'other' }, { dark: false, mobile: false }, shown)).toThrow();
  expect(() => makePreview(project.files, manifest, { ...response, revision: 'installed' })).toThrow();
  response.view.panels.push({ id: 'preview-dialog-1', title: '面板', text: '正文' });
  const merged = makePreview(project.files, manifest, response);
  expect(new Set(merged.item.view.panels.map(p => p.id)).size).toBe(2);
});
