// 纯手动触发的只读版本检查（Huyasi OTA）：
// - 绝不在启动时自动请求，仅用户于「关于」页点击「检查更新」时执行；
// - 只发只读 GET（credentials: 'omit'），不携带任何设备号、用户 ID 或本地数据；
// - 下载走系统浏览器直链并展示完整 SHA256，绝不静默热更新。
import { isAndroid } from '../platform';

export const OTA_PORTAL_URL = 'https://ota.huyasi.top/mori/';
export const OTA_META_BASE = 'https://ota.huyasi.top/meta/apps';

export interface OtaFileEntry {
  name: string;
  size: number;
  sha256: string;
  updated_at: string;
  url: string;
}

export interface OtaChannelManifest {
  name: string;
  generated_at?: string;
  count: number;
  latest: OtaFileEntry | null;
  files?: OtaFileEntry[];
}

export type UpdateCheckResult =
  | {
      status: 'update-available' | 'up-to-date';
      currentVersion: string;
      remoteVersion: string;
      file: OtaFileEntry;
      channel: string;
    }
  | {
      status: 'empty' | 'error';
      currentVersion: string;
      channel: string;
      message: string;
    };

export type VersionTuple = [number, number, number, number];

/** 从版本号或安装包文件名中解析 [major, minor, patch, stRev] */
export function parseVersionTuple(input: string): VersionTuple | null {
  const m = input.match(/v?(\d+)\.(\d+)\.(\d+)(?:[+._-]st[._-]?(\d+))?/i);
  if (!m) return null;
  return [
    Number(m[1]),
    Number(m[2]),
    Number(m[3]),
    m[4] ? Number(m[4]) : 0,
  ];
}

export function compareVersionTuples(a: VersionTuple, b: VersionTuple): -1 | 0 | 1 {
  for (let i = 0; i < 4; i++) {
    if (a[i] < b[i]) return -1;
    if (a[i] > b[i]) return 1;
  }
  return 0;
}

export function formatVersionLabel(input: string): string {
  const t = parseVersionTuple(input);
  if (!t) return input;
  const base = `${t[0]}.${t[1]}.${t[2]}`;
  return t[3] > 0 ? `${base}+st.${t[3]}` : base;
}

export function formatFileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '—';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

function matchesPlatform(name: string, android: boolean): boolean {
  const lower = name.toLowerCase();
  if (android) return lower.endsWith('.apk');
  return lower.endsWith('.zip') || lower.endsWith('.7z') || lower.endsWith('.exe');
}

/** 从清单中挑出当前平台版本号最高的安装包 */
export function pickPlatformFile(manifest: OtaChannelManifest, android: boolean): OtaFileEntry | null {
  const pool = (manifest.files && manifest.files.length > 0)
    ? manifest.files
    : manifest.latest
      ? [manifest.latest]
      : [];
  const filtered = pool.filter((f) => matchesPlatform(f.name, android));
  const candidates = filtered.length > 0 ? filtered : pool;
  if (candidates.length === 0) return null;

  let best = candidates[0];
  let bestVer = parseVersionTuple(best.name);
  for (let i = 1; i < candidates.length; i++) {
    const cur = candidates[i];
    const curVer = parseVersionTuple(cur.name);
    if (curVer && (!bestVer || compareVersionTuples(curVer, bestVer) > 0)) {
      best = cur;
      bestVer = curVer;
    }
  }
  return best;
}

async function fetchManifest(
  url: string,
  fetchImpl: typeof fetch,
  timeoutMs: number,
): Promise<{ ok: true; data: OtaChannelManifest } | { ok: false; status: number }> {
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), timeoutMs);
  try {
    const res = await fetchImpl(url, {
      method: 'GET',
      cache: 'no-store',
      credentials: 'omit',
      signal: ctrl.signal,
    });
    if (!res.ok) return { ok: false, status: res.status };
    const data = (await res.json()) as OtaChannelManifest;
    return { ok: true, data };
  } finally {
    clearTimeout(timer);
  }
}

export interface CheckUpdateOptions {
  isAndroid?: boolean;
  fetchImpl?: typeof fetch;
  timeoutMs?: number;
}

export async function checkForAppUpdate(
  currentVersion: string,
  opts: CheckUpdateOptions = {},
): Promise<UpdateCheckResult> {
  const android = opts.isAndroid ?? isAndroid;
  const fetchImpl = opts.fetchImpl ?? fetch;
  const timeoutMs = opts.timeoutMs ?? 8000;
  const primaryChannel = android ? 'MoriTavern-Android' : 'MoriTavern-Windows';

  try {
    let channel = primaryChannel;
    let resp = await fetchManifest(`${OTA_META_BASE}/${encodeURIComponent(primaryChannel)}.json`, fetchImpl, timeoutMs);
    if (!resp.ok && resp.status === 404) {
      channel = 'MoriTavern';
      resp = await fetchManifest(`${OTA_META_BASE}/MoriTavern.json`, fetchImpl, timeoutMs);
    }
    if (!resp.ok) {
      if (resp.status === 404) {
        return {
          status: 'empty',
          currentVersion,
          channel,
          message: '下载站尚未发布该平台的安装包，可稍后重试或直接打开下载站查看。',
        };
      }
      return {
        status: 'error',
        currentVersion,
        channel,
        message: `更新服务返回状态 ${resp.status}，请稍后重试。`,
      };
    }

    const picked = pickPlatformFile(resp.data, android);
    if (!picked) {
      return {
        status: 'empty',
        currentVersion,
        channel,
        message: '下载站清单中暂无可用安装包。',
      };
    }

    const curTuple = parseVersionTuple(currentVersion);
    const remoteTuple = parseVersionTuple(picked.name);
    const remoteVersion = formatVersionLabel(picked.name);
    const hasUpdate =
      curTuple !== null && remoteTuple !== null
        ? compareVersionTuples(remoteTuple, curTuple) > 0
        : false;

    return {
      status: hasUpdate ? 'update-available' : 'up-to-date',
      currentVersion,
      remoteVersion,
      file: picked,
      channel,
    };
  } catch (e) {
    const err = e as Error;
    const isAbort = err?.name === 'AbortError';
    return {
      status: 'error',
      currentVersion,
      channel: primaryChannel,
      message: isAbort
        ? '检查更新超时，请检查网络连接或直接访问下载站。'
        : `检查更新失败：${err?.message || '网络不可达'}`,
    };
  }
}
