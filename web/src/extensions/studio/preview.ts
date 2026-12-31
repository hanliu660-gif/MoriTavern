import type { PluginEvent, PackageFile, PluginManifest, RunResult, UiPresentation } from '../contract';
import type { PreviewRequest } from '../studio-contract';
import { createPresentation } from '../assets';

export interface PreviewState {
  manifest: PluginManifest;
  item: UiPresentation;
  storage: RunResult['storage'];
  actions: RunResult['actions'];
  logs: RunResult['logs'];
  elapsedMs: number;
  subscriptions: RunResult['subscriptions'];
}

/** 预览只消费显示数据。任何操作都只做文字展示，本模块没有宿主数据和执行接口。 */
export function makePreview(files: PackageFile[], manifest: PluginManifest, reply: RunResult): PreviewState {
  if (reply.revision !== 'preview') throw new Error('未收到独立的预览结果。');
  const panels = [...reply.view.panels];
  const actions = [];
  for (const action of reply.actions) {
    if (action.type === 'ui.dialog') {
      let id = 'preview-dialog-' + panels.length;
      while (panels.some(p => p.id === id)) id += '-';
      panels.push({ ...action.panel, id });
    } else actions.push(action);
  }
  return {
    manifest,
    item: createPresentation(manifest, files, { ...reply.view, panels }),
    actions, logs: reply.logs, elapsedMs: reply.elapsedMs,
    storage: reply.storage, subscriptions: reply.subscriptions,
  };
}

export function previewRequest(
  files: PackageFile[], event: PluginEvent, appearance: { dark: boolean; mobile: boolean }, preview: PreviewState | null,
): PreviewRequest {
  if (event.type === 'action') {
    const view = preview?.item.view;
    const controls = view && [...view.buttons, ...view.shortcuts, ...view.panels.flatMap(p => p.buttons ?? [])];
    if (!event.id || !controls?.some(c => c.id === event.id)) throw new Error('这个预览操作已经失效，请重新运行。');
  }
  return {
    files: files.map(f => ({ ...f })),
    event: { ...event }, appearance: { ...appearance },
    ...(preview ? { storage: preview.storage } : {}),
  };
}
