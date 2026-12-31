import { vi } from 'vitest';
import type { PackageFile, RunResult } from '../contract';
import type { StudioHost } from '../studio-contract';
import { blankProject, readManifest } from './files';

export function reply(extra: Partial<RunResult> = {}): RunResult {
  return {
    revision: 'preview', elapsedMs: 4, subscriptions: [], storage: {}, actions: [], logs: [],
    view: { panels: [{ id: 'demo', title: '演示面板', text: '预览内容', buttons: [{ id: 'mark', label: '记一笔' }] }],
      buttons: [], shortcuts: [] },
    ...extra,
  };
}

export const demoChange = () => ({
  summary: '调整初始面板',
  changes: [{ path: 'main.js', text: 'mori.ui.toast("<b>未执行</b>");' }],
});

export function studioHost(libraryId = 'demo'): StudioHost {
  const demo = blankProject();
  return {
    libraryId, examples: [{ ...demo, name: '纸间测试', id: 'sample.one', summary: '本地示例' }],
    inspect: vi.fn(async (files: PackageFile[]) => ({ manifest: readManifest(files), files, digest: 'local-demo' })),
    preview: vi.fn(async () => reply()),
    propose: vi.fn(async () => demoChange()),
    pack: vi.fn(async () => {}), install: vi.fn(async () => true),
  };
}

export function gate<T>() {
  let finish: (v: T) => void = () => { throw new Error('等待回执的夹具未初始化'); };
  const promise = new Promise<T>(resolve => { finish = resolve; });
  return { promise, finish };
}
