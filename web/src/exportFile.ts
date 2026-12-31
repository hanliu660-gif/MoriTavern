// 统一导出文件保存（L1 纯能力层，文本 + 二进制全覆盖）：
//  - Android Tauri：经本地内嵌后端 /api/export/native-save 同步写入公共「下载/MoriTavern」（免权限、无 JNI 体积上限、回传真实路径与错误）；
//  - 桌面 Tauri：系统保存对话框，用户选定路径后用 plugin-fs 写入文本/二进制，回传真实绝对路径（支持「打开所在目录」）；
//  - 浏览器：优先 File System Access API 弹保存对话框，不可用时回退常规下载并如实标注「浏览器下载目录」。

declare global {
  interface Window {
    showSaveFilePicker?: (options?: {
      suggestedName?: string;
      types?: Array<{ description: string; accept: Record<string, string[]> }>;
    }) => Promise<FileSystemFileHandle>;
  }
}

import { isTauri } from '@tauri-apps/api/core';
import { isAndroidTauri } from './platform';
import { authorizedFetch, BASE, retryOnUnauthorized } from './api/client';

export type ExportChannel = 'dialog' | 'downloads' | 'share' | 'picker' | 'browser';

export interface ExportResult {
  saved: boolean;
  /** 实际文件名（用户在保存对话框改名或安卓自动去重后反映最终名称） */
  fileName: string;
  /** 桌面端落盘的完整本地绝对路径（供「打开所在目录」定位） */
  path?: string;
  /** 面向用户的清晰保存位置描述 */
  locationLabel: string;
  /** 实际使用的导出通道 */
  via: ExportChannel;
}

export interface SaveBlobOptions {
  filterName?: string;
  extensions?: string[];
  mimeType?: string;
}

/** 清洗导出文件名：剔除路径分隔符、控制字符与 Windows/Android 非法字符，保留中文与扩展名。 */
export function sanitizeExportFileName(raw: string, fallback = 'export'): string {
  let noCtrl = '';
  for (const ch of raw) {
    const code = ch.charCodeAt(0);
    noCtrl += code < 0x20 || code === 0x7f ? '_' : ch;
  }
  const cleaned = noCtrl
    .replace(/[\\/:*?"<>|]/g, '_')
    .replace(/\s+/g, ' ')
    .trim()
    .replace(/^\.+|\.+$/g, '');
  if (!cleaned || /^_+$/.test(cleaned)) return fallback;
  return cleaned;
}

/** 从完整路径或文件名中取出末段文件名（同时兼容 Windows `\` 与 POSIX `/`）。 */
export function extractFileBasename(pathOrName: string, fallback: string): string {
  const parts = pathOrName.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] || fallback;
}

const MIME_BY_EXT: Record<string, { filterName: string; extensions: string[]; mimeType: string }> = {
  json: { filterName: 'JSON', extensions: ['json'], mimeType: 'application/json' },
  jsonl: { filterName: 'SillyTavern Chat (.jsonl)', extensions: ['jsonl'], mimeType: 'application/x-ndjson' },
  ndjson: { filterName: 'NDJSON', extensions: ['ndjson', 'jsonl'], mimeType: 'application/x-ndjson' },
  html: { filterName: 'HTML 网页', extensions: ['html', 'htm'], mimeType: 'text/html' },
  htm: { filterName: 'HTML 网页', extensions: ['htm', 'html'], mimeType: 'text/html' },
  md: { filterName: 'Markdown', extensions: ['md'], mimeType: 'text/markdown' },
  patch: { filterName: 'Patch', extensions: ['patch', 'diff'], mimeType: 'text/x-patch' },
  diff: { filterName: 'Patch', extensions: ['diff', 'patch'], mimeType: 'text/x-patch' },
  txt: { filterName: '文本文件', extensions: ['txt'], mimeType: 'text/plain' },
  png: { filterName: 'PNG 图片', extensions: ['png'], mimeType: 'image/png' },
  jpg: { filterName: 'JPEG 图片', extensions: ['jpg', 'jpeg'], mimeType: 'image/jpeg' },
  jpeg: { filterName: 'JPEG 图片', extensions: ['jpeg', 'jpg'], mimeType: 'image/jpeg' },
  webp: { filterName: 'WebP 图片', extensions: ['webp'], mimeType: 'image/webp' },
  gif: { filterName: 'GIF 图片', extensions: ['gif'], mimeType: 'image/gif' },
  svg: { filterName: 'SVG 图片', extensions: ['svg'], mimeType: 'image/svg+xml' },
  zip: { filterName: 'ZIP 压缩包', extensions: ['zip'], mimeType: 'application/zip' },
};

const EXT_BY_MIME: Record<string, string> = {
  'image/png': 'png',
  'image/jpeg': 'jpg',
  'image/jpg': 'jpg',
  'image/webp': 'webp',
  'image/gif': 'gif',
  'image/svg+xml': 'svg',
};

/** 按扩展名推断对话框过滤器与 MIME 类型。 */
export function inferFileType(
  fileName: string,
  mimeHint?: string,
): { filterName: string; extensions: string[]; mimeType: string } {
  const dot = fileName.lastIndexOf('.');
  const ext = dot >= 0 ? fileName.slice(dot + 1).toLowerCase() : '';
  const hit = MIME_BY_EXT[ext];
  if (hit) {
    return {
      filterName: hit.filterName,
      extensions: hit.extensions,
      mimeType: mimeHint?.split(';')[0]?.trim() || hit.mimeType,
    };
  }
  const cleanMime = mimeHint?.split(';')[0]?.trim() || 'application/octet-stream';
  return {
    filterName: ext ? `${ext.toUpperCase()} 文件` : '文件',
    extensions: ext ? [ext] : ['bin'],
    mimeType: cleanMime,
  };
}

/** 生成面向用户的保存位置说明文本。 */
export function formatExportLocation(res: ExportResult): string {
  if (!res.saved) return '';
  switch (res.via) {
    case 'dialog':
      return res.path ? `保存位置：${res.path}` : `文件名：${res.fileName}`;
    case 'downloads':
      return `保存位置：${res.locationLabel}`;
    case 'share':
      return res.locationLabel || `已调起系统分享：${res.fileName}`;
    case 'picker':
      return `文件名：${res.fileName}（已保存至你选择的目录）`;
    case 'browser':
      return `文件名：${res.fileName}（请查看浏览器「下载」目录）`;
  }
}

/** 桌面 Tauri：在系统文件管理器中打开并选中已导出的文件。 */
export async function revealExportedFile(path: string): Promise<boolean> {
  if (!path || isAndroidTauri || !isTauri()) return false;
  try {
    const { emit } = await import('@tauri-apps/api/event');
    await emit('kedai://reveal-file', { path });
    return true;
  } catch (e) {
    console.warn('[kedai] 打开所在目录失败', e);
    return false;
  }
}

/**
 * 浏览器常规下载(不弹保存对话框,位置由浏览器决定):
 * 临时 a[download] 触发点击;ObjectURL 延时 1s 回收(立即 revoke 在部分浏览器会截断下载)。
 */
export function downloadBlob(fileName: string, blob: Blob): void {
  const url = URL.createObjectURL(blob);
  try {
    const a = document.createElement('a');
    a.href = url;
    a.download = sanitizeExportFileName(fileName, 'export');
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
  } finally {
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }
}

/** Android Tauri：经本地后端同步写入公共「下载/MoriTavern」目录（支持大体积与任意二进制，绝不吞错）。 */
async function saveViaAndroidNative(
  fileName: string,
  body: Blob | Uint8Array | string,
  mode: 'downloads' | 'share' = 'downloads',
): Promise<ExportResult> {
  const payload = body instanceof Uint8Array ? new Blob([new Uint8Array(body)]) : body;
  const qs = `name=${encodeURIComponent(fileName)}&mode=${mode}`;
  const res = await retryOnUnauthorized(() =>
    authorizedFetch(
      `${BASE}/export/native-save?${qs}`,
      {
        method: 'POST',
        headers: { 'Content-Type': 'application/octet-stream' },
        body: payload,
      },
      false,
    ),
  );
  if (!res.ok) {
    let errText = `导出失败（HTTP ${res.status}）`;
    try {
      const json = (await res.json()) as { error?: string };
      if (json.error) errText = json.error;
    } catch {
      /* 非 JSON 错误体忽略 */
    }
    throw new Error(errText);
  }
  const data = (await res.json()) as {
    ok?: boolean; mode?: string; location?: string; file_name?: string;
  };
  const actualName = data?.file_name;
  const location = data?.location;
  if (data?.ok !== true || data.mode !== mode || typeof actualName !== 'string' || !actualName.trim()
      || typeof location !== 'string' || !location.trim()
      || (mode === 'downloads' && extractFileBasename(location, '') !== actualName)) {
    throw new Error('未收到完整的导出回执，请检查下载目录后重试。');
  }
  return {
    saved: true,
    fileName: actualName,
    locationLabel: location,
    via: mode,
  };
}

/** 浏览器保存回退：优先 File System Access API 选位置，失败/不支持时回退常规下载。 */
async function saveViaBrowser(
  fileName: string,
  blob: Blob,
  filterName: string,
  extensions: string[],
  mimeType: string,
): Promise<ExportResult> {
  const cleanMime = mimeType.split(';')[0]?.trim() || 'application/octet-stream';
  if (typeof window !== 'undefined' && window.showSaveFilePicker) {
    try {
      const handle = await window.showSaveFilePicker({
        suggestedName: fileName,
        types: [
          {
            description: filterName,
            accept: { [cleanMime]: extensions.map((e) => (e.startsWith('.') ? e : `.${e}`)) },
          },
        ],
      });
      const writable = await handle.createWritable();
      await writable.write(blob);
      await writable.close();
      const actualName = handle.name || fileName;
      return {
        saved: true,
        fileName: actualName,
        locationLabel: `${actualName}（已保存至你选择的位置）`,
        via: 'picker',
      };
    } catch (e) {
      if ((e as Error).name === 'AbortError') {
        return { saved: false, fileName, locationLabel: '', via: 'picker' };
      }
      console.warn('保存对话框不可用,回退常规下载', e);
    }
  }
  downloadBlob(fileName, blob);
  return {
    saved: true,
    fileName,
    locationLabel: `浏览器「下载」目录/${fileName}`,
    via: 'browser',
  };
}

/**
 * 统一保存文本文件，返回含真实路径/位置描述的 ExportResult。
 * - `saved === false` 表示用户在保存对话框中点了「取消」；
 * - 写入失败则抛出异常由调用方提示错误。
 */
export async function saveTextFile(
  fileName: string,
  content: string,
  filterName: string,
  extensions: string[],
  mimeType: string,
): Promise<ExportResult> {
  const safeName = sanitizeExportFileName(fileName, `export.${extensions[0] || 'txt'}`);
  if (isAndroidTauri) {
    return saveViaAndroidNative(safeName, new Blob([content], { type: mimeType }), 'downloads');
  }
  if (isTauri()) {
    const { save } = await import('@tauri-apps/plugin-dialog');
    const { writeTextFile } = await import('@tauri-apps/plugin-fs');
    const path = await save({
      defaultPath: safeName,
      filters: [{ name: filterName, extensions }],
    });
    if (!path) {
      return { saved: false, fileName: safeName, locationLabel: '', via: 'dialog' };
    }
    try {
      await writeTextFile(path, content, { createNew: true });
    } catch {
      throw new Error('未能新建导出文件。请换一个未使用的文件名，并检查目录权限和可用空间。');
    }
    return {
      saved: true,
      fileName: extractFileBasename(path, safeName),
      path,
      locationLabel: path,
      via: 'dialog',
    };
  }
  const blob = new Blob([content], { type: mimeType });
  return saveViaBrowser(safeName, blob, filterName, extensions, mimeType);
}

/**
 * 统一保存二进制文件（PNG 角色卡 / 原图 / ZIP 等），桌面弹原生保存对话框，
 * 安卓直写公共「下载/MoriTavern」，浏览器优先 Picker 再回退常规下载。
 */
export async function saveBinaryFile(
  fileName: string,
  data: Blob | Uint8Array,
  filterName: string,
  extensions: string[],
  mimeType = 'application/octet-stream',
): Promise<ExportResult> {
  const safeName = sanitizeExportFileName(fileName, `export.${extensions[0] || 'bin'}`);
  if (isAndroidTauri) {
    return saveViaAndroidNative(safeName, data, 'downloads');
  }
  if (isTauri()) {
    const { save } = await import('@tauri-apps/plugin-dialog');
    const { writeFile } = await import('@tauri-apps/plugin-fs');
    const path = await save({
      defaultPath: safeName,
      filters: [{ name: filterName, extensions }],
    });
    if (!path) {
      return { saved: false, fileName: safeName, locationLabel: '', via: 'dialog' };
    }
    const bytes = data instanceof Uint8Array ? data : new Uint8Array(await data.arrayBuffer());
    try {
      await writeFile(path, bytes, { createNew: true });
    } catch {
      throw new Error('未能新建导出文件。请换一个未使用的文件名，并检查目录权限和可用空间。');
    }
    return {
      saved: true,
      fileName: extractFileBasename(path, safeName),
      path,
      locationLabel: path,
      via: 'dialog',
    };
  }
  const blob = data instanceof Blob ? data : new Blob([new Uint8Array(data)], { type: mimeType });
  return saveViaBrowser(safeName, blob, filterName, extensions, mimeType);
}

/** 按文件名自动推断格式并保存 Blob（文本/二进制通用，适合后端直接返回 Blob 的导出接口）。 */
export async function saveBlobFile(
  fileName: string,
  blob: Blob,
  opts: SaveBlobOptions = {},
): Promise<ExportResult> {
  const safeName = sanitizeExportFileName(fileName, 'export.bin');
  const inferred = inferFileType(safeName, opts.mimeType || blob.type);
  return saveBinaryFile(
    safeName,
    blob,
    opts.filterName ?? inferred.filterName,
    opts.extensions ?? inferred.extensions,
    opts.mimeType ?? inferred.mimeType,
  );
}

/** 保存 JSON 导出文件。 */
export function saveExportFile(fileName: string, content: string): Promise<ExportResult> {
  return saveTextFile(fileName, content, 'JSON', ['json'], 'application/json');
}

/** 保存 SillyTavern `.jsonl` 聊天记录（专用过滤器与 NDJSON MIME）。 */
export function saveJsonlFile(fileName: string, content: string): Promise<ExportResult> {
  return saveTextFile(fileName, content, 'SillyTavern Chat (.jsonl)', ['jsonl'], 'application/x-ndjson');
}

/** 保存 HTML 阅读版 / 图文纪念集。 */
export function saveHtmlFile(fileName: string, content: string): Promise<ExportResult> {
  return saveTextFile(fileName, content, 'HTML 网页', ['html', 'htm'], 'text/html');
}

/** 保存 Markdown 阅读版。 */
export function saveMarkdownFile(fileName: string, content: string): Promise<ExportResult> {
  return saveTextFile(fileName, content, 'Markdown', ['md'], 'text/markdown');
}

/** 拉取本地图片资源并经统一通道保存原图（修复安卓 WebView 点击 `<a download>` 跳走页面问题）。 */
export async function saveImageFromUrl(url: string, fallbackName: string): Promise<ExportResult> {
  const res = await retryOnUnauthorized(() => authorizedFetch(url, { method: 'GET' }, false));
  if (!res.ok) {
    throw new Error(`下载图片失败（HTTP ${res.status}）`);
  }
  const blob = await res.blob();
  const mime = (blob.type || res.headers.get('content-type') || 'image/png').split(';')[0]?.trim().toLowerCase() || 'image/png';
  const safeBase = sanitizeExportFileName(fallbackName, 'moritavern-image');
  const hasImgExt = /\.(png|jpe?g|webp|gif|svg)$/i.test(safeBase);
  const ext = EXT_BY_MIME[mime] ?? 'png';
  const finalName = hasImgExt ? safeBase : `${safeBase}.${ext}`;
  return saveBlobFile(finalName, blob, { mimeType: mime });
}
