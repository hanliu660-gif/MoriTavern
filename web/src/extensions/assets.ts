import type { PackageFile, PluginManifest, PluginView, UiPresentation } from './contract';

// 安装与预览均先由宿主检查源包。视图拿不到脚本、音频、本机路径或任意网址。
export function imageType(path: string, data: string): string | null {
  if (path.length > 120 || !path.startsWith('assets/') || /[\\:%?#\p{Cc}]/u.test(path)
    || path.split('/').some(segment => !segment || segment.startsWith('.') || segment.trim() !== segment)) return null;
  if (!data || data.length > 2_796_204 || data.length % 4 !== 0 || /[^a-zA-Z0-9+/=]/.test(data)
    || data.slice(0,-2).includes('=')) return null;
  let header: string;
  try { header = atob(data.slice(0,24)); } catch { return null; }
  if (/\.png$/i.test(path) && header.startsWith('\x89PNG\r\n\x1a\n')) return 'image/png';
  if (/\.jpe?g$/i.test(path) && header.startsWith('\xff\xd8\xff')) return 'image/jpeg';
  if (/\.webp$/i.test(path) && header.startsWith('RIFF') && header.slice(8,12) === 'WEBP') return 'image/webp';
  return null;
}

export function createPresentation(
  manifest: PluginManifest, files: PackageFile[], view: PluginView,
): UiPresentation {
  const assets: Record<string, string> = Object.create(null);
  const paths = new Set(manifest.assets);
  for (const file of files) {
    if (!paths.has(file.path) || !file.base64) continue;
    const mime = imageType(file.path, file.base64);
    if (mime) assets[file.path] = 'data:' + mime + ';base64,' + file.base64;
  }
  return { id: manifest.id, name: manifest.name, view, assets };
}

