import { CAPABILITIES, type PackageFile, type PluginManifest } from '../contract';
import type { StudioSource } from '../studio-contract';

const MAX_FILES = 64;
const MAX_SOURCE = 256 * 1024;
export const MAX_ASSET = 2 * 1024 * 1024;
export const MAX_PACKAGE = 6 * 1024 * 1024;
export const MANDATORY = ['manifest.json', 'main.js'] as const;
const media = new Map([
  ['png', 'image/png'], ['jpg', 'image/jpeg'], ['jpeg', 'image/jpeg'],
  ['webp', 'image/webp'], ['mp3', 'audio/mpeg'], ['wav', 'audio/wav'],
]);

const encoder = new TextEncoder();
export function utf8Bytes(text: string): number { return encoder.encode(text).length; }
export function sizeLabel(bytes: number): string {
  if (bytes < 1024) return bytes + ' B';
  return bytes >= 1024 * 1024 ? (bytes / (1024 * 1024)).toFixed(1) + ' MiB' : (bytes / 1024).toFixed(1) + ' KiB';
}

export function uniqueId(): string {
  const id = globalThis.crypto?.randomUUID?.();
  return id ?? Date.now().toString(36) + '-' + Math.random().toString(36).slice(2);
}

export function blankProject(): StudioSource {
  const name = '未命名插件';
  const manifest: PluginManifest = {
    apiVersion: 1, id: 'local.p' + uniqueId(), name, author: '本地创作者', version: '1.0.0',
    minHostVersion: '0.5.5', entry: 'main.js', description: '', types: ['panel'],
    permissions: ['ui'], assets: [], settings: {},
  };
  return { name, files: [
    { path: 'manifest.json', text: JSON.stringify(manifest, null, 2) + '\n' },
    { path: 'main.js', text: [
      '// 试着修改标题和正文，再点预览。',
      'mori.ui.panel({',
      "  id: 'welcome',",
      "  title: '我的第一张面板',",
      "  text: '在这里写下故事的开场。'",
      '});',
      '',
    ].join('\n') },
  ] };
}

export function isObject(input: unknown): input is Record<string, unknown> {
  return !!input && typeof input === 'object' && !Array.isArray(input);
}

/** 只判定编辑器可以安全读取的字段。完整语法、权限及宿主兼容性由 inspect 再确认。 */
export function readManifest(files: PackageFile[]): PluginManifest {
  const file = files.find(f => f.path === 'manifest.json');
  let value: unknown;
  try { value = JSON.parse(file?.text ?? ''); }
  catch { throw new Error('manifest.json 暂时无法解析，请检查 JSON 格式。'); }
  assertEditableManifest(value);
  return value;
}

function assertEditableManifest(value: unknown): asserts value is PluginManifest {
  if (!isObject(value) || value.apiVersion !== 1 || value.entry !== 'main.js'
      || !['id', 'name', 'version', 'minHostVersion', 'author'].every(k => typeof value[k] === 'string')
      || !Array.isArray(value.assets) || !value.assets.every(v => typeof v === 'string')
      || !Array.isArray(value.types) || !value.types.every(v => ['theme', 'panel', 'story', 'utility'].includes(v))
      || !Array.isArray(value.permissions) || !value.permissions.every(v => CAPABILITIES.includes(v))
      || !isObject(value.settings) || (value.description !== undefined && typeof value.description !== 'string')) {
    throw new Error('manifest.json 的清单字段不完整，请检查入口、类型、权限、资源和设置。');
  }
}

export function requiredFile(path: string): boolean {
  return MANDATORY.some(file => file === path);
}

export function fileKind(path: string): string {
  if (typeof path !== 'string' || !path || utf8Bytes(path) > 120) {
    throw new Error('包内路径不能为空，且不能超过 120 个 UTF-8 字节。');
  }
  const parts = path.split('/');
  const bad = parts.some(part =>
    !/^[\p{L}\p{N} _.-]+$/u.test(part)
    || /^[ .]|[ .]$/.test(part)
    || /^(con|prn|aux|nul|(?:com|lpt)[1-9¹²³]) *(?:\.|$)/i.test(part));
  if (bad) throw new Error('请使用包内相对路径，不能包含隐藏名、设备名、反斜杠或空目录。');
  if (requiredFile(path) || path === 'README.md' || /^(?:ui|locales)\/[^/]+\.json$/.test(path)) return 'text';
  if (parts[0] === 'assets' && parts.length >= 2 && parts.at(-1)?.includes('.')) {
    const mime = media.get(path.slice(path.lastIndexOf('.') + 1));
    if (mime) return mime;
  }
  throw new Error('仅支持清单、入口、README.md、ui 或 locales 下的 JSON 以及 assets 下的图片或音频。');
}

function signature(bytes: string, mime: string): boolean {
  switch (mime) {
    case 'image/png': return bytes.startsWith('\x89PNG\r\n\x1a\n');
    case 'image/jpeg': return bytes.startsWith('\xff\xd8\xff');
    case 'image/webp': return bytes.startsWith('RIFF') && bytes.slice(8, 12) === 'WEBP';
    case 'audio/wav': return bytes.startsWith('RIFF') && bytes.slice(8, 12) === 'WAVE';
    case 'audio/mpeg': return bytes.startsWith('ID3') || (bytes.charCodeAt(0) === 255 && (bytes.charCodeAt(1) & 224) === 224);
    default: return false;
  }
}

export function fileSize(file: PackageFile): number {
  if (file.text !== undefined) return utf8Bytes(file.text);
  return Math.floor(file.base64.replace(/=+$/, '').length * 3 / 4);
}

export function checkFileSet(files: PackageFile[], strict = false): void {
  if (!Array.isArray(files) || files.length > MAX_FILES) throw new Error('每个插件最多 64 个文件。');
  const seen = new Set<string>();
  const assets = new Set<string>();
  let total = 0;
  for (const f of files) {
    const kind = fileKind(f.path);
    const path = f.path.toLowerCase();
    if (seen.has(path)) throw new Error('存在重名文件，请同时检查大小写。');
    seen.add(path);
    if (Object.keys(f).length !== 2) throw new Error('包内文件格式不正确。');
    if (kind === 'text') {
      if (typeof f.text !== 'string') throw new Error(f.path + ' 必须是文本。');
      if (strict && f.text.includes('\0')) throw new Error(f.path + ' 不能包含空字节。');
      const length = utf8Bytes(f.text);
      const limit = path === 'manifest.json' ? 24 * 1024 : MAX_SOURCE;
      if (length > limit) throw new Error(f.path + ' 超过 ' + sizeLabel(limit) + '。');
      if (strict && path.endsWith('.json')) {
        try { JSON.parse(f.text); }
        catch { throw new Error(f.path + ' 的 JSON 格式不正确。'); }
      }
      total += length;
    } else {
      if (typeof f.base64 !== 'string' || f.base64.length > Math.ceil(MAX_ASSET / 3) * 4) {
        throw new Error('资源无效或超过单个文件 2 MiB 的限制。');
      }
      let bytes: string;
      try { bytes = atob(f.base64); }
      catch { throw new Error(f.path + ' 的编码无效。'); }
      if (bytes.length > MAX_ASSET || !signature(bytes, kind)) throw new Error(f.path + ' 的文件头与格式不符或资源过大。');
      total += bytes.length;
      assets.add(f.path);
    }
    if (total > MAX_PACKAGE) throw new Error('全部文件合计不能超过 6 MiB。');
  }
  if (MANDATORY.some(key => !seen.has(key))) throw new Error('请保留 manifest.json 和 main.js。');
  for (const path of seen) {
    for (let i = path.indexOf('/'); i >= 0; i = path.indexOf('/', i + 1)) {
      if (seen.has(path.slice(0, i))) throw new Error('同一名称不能同时用作目录和文件。');
    }
  }
  if (!strict) return;
  const manifest = readManifest(files);
  const listed = new Set(manifest.assets);
  if (listed.size !== manifest.assets.length || listed.size !== assets.size || [...assets].some(p => !listed.has(p))) {
    throw new Error('manifest.json 中的资源列表与文件不一致，请核对 assets。');
  }
}

export function mutateFile(files: PackageFile[], oldPath: string | null, next: PackageFile | null): PackageFile[] {
  if (oldPath !== null && !files.some(f => f.path === oldPath)) throw new Error('要修改的文件已不存在。');
  if (oldPath && requiredFile(oldPath) && oldPath !== next?.path) throw new Error('清单和入口脚本不能删除或改名。');
  if (next && oldPath && fileKind(oldPath) !== fileKind(next.path)) throw new Error('改名时请保留原文件类型。');
  let updated = oldPath === null && next ? [...files, next] :
    files.flatMap(f => f.path !== oldPath ? [f] : next ? [next] : []);
  if ((oldPath && fileKind(oldPath) !== 'text') || (next && fileKind(next.path) !== 'text')) {
    const manifest = readManifest(files);
    const assets = updated.filter(f => f.base64 !== undefined).map(f => f.path);
    updated = updated.map(f => f.path === 'manifest.json'
      ? { path: f.path, text: JSON.stringify({ ...manifest, assets }, null, 2) + '\n' } : f);
  }
  checkFileSet(updated);
  return updated;
}

export async function importResource(files: PackageFile[], path: string, bytes: Uint8Array, replace = false) {
  if (fileKind(path) === 'text') throw new Error('请选择 assets 下的图片或音频。');
  if (bytes.length > MAX_ASSET) throw new Error('单个资源不能超过 2 MiB。');
  let binary = '';
  for (let i = 0; i < bytes.length; i += 8192) binary += String.fromCharCode(...bytes.subarray(i, i + 8192));
  return mutateFile(files, replace ? path : null, { path, base64: btoa(binary) });
}
