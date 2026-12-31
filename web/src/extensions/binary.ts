const MAX_ARCHIVE = 7 * 1024 * 1024;

export function encodeBytes(bytes: Uint8Array): string {
  const parts = [];
  for (let offset = 0; offset < bytes.length; offset += 0x4000) {
    parts.push(String.fromCharCode(...bytes.subarray(offset, offset + 0x4000)));
  }
  return btoa(parts.join(''));
}

export function archiveBytes(raw: string): Uint8Array {
  if (!raw || raw.length > 4 * Math.ceil(MAX_ARCHIVE / 3)) throw new Error('插件包为空或超过 7 MiB。');
  let binary: string;
  try { binary = atob(raw); } catch { throw new Error('插件包内容不完整。'); }
  if (!binary.startsWith('PK\x03\x04') || binary.length > MAX_ARCHIVE) throw new Error('请使用完整的 .moriplugin 插件包。');
  return Uint8Array.from(binary, ch => ch.charCodeAt(0));
}

export async function readArchive(file: File): Promise<string> {
  if (!file.name.toLowerCase().endsWith('.moriplugin')) throw new Error('请选择 .moriplugin 插件包。');
  if (!file.size || file.size > MAX_ARCHIVE) throw new Error('插件包为空或超过 7 MiB。');
  return encodeBytes(new Uint8Array(await file.arrayBuffer()));
}
