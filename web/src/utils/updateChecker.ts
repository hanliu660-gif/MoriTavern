// 纯手动触发的只读版本检查（Huyasi OTA）：
// - 绝不在启动时自动请求，仅用户于「关于」页点击「检查更新」时执行；
// - 只发只读 GET（credentials: 'omit'），不携带任何设备号、用户 ID 或本地数据；
// - 下载走系统浏览器直链并展示完整 SHA256，绝不静默热更新。
import { isAndroid } from '../platform';

export const OTA_PORTAL_URL = 'https://ota.huyasi.top/mori/';
export const OTA_META_BASE = 'https://ota.huyasi.top/meta/apps';
export const GITHUB_COMMITS_API = 'https://api.github.com/repos/hanliu660-gif/MoriTavern/commits?per_page=8';

export interface LiveChangelogEntry {
  id: string;
  tag: string;
  title: string;
  date: string;
  kind: 'commit' | 'patch' | 'release';
  url?: string;
}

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

export type UpdateKind = 'full' | 'web-patch';

export type UpdateCheckResult =
  | {
      status: 'update-available' | 'up-to-date';
      updateKind: UpdateKind;
      currentVersion: string;
      remoteVersion: string;
      file: OtaFileEntry;
      channel: string;
      recentOta?: LiveChangelogEntry[];
    }
  | {
      status: 'empty' | 'error';
      currentVersion: string;
      channel: string;
      message: string;
    };

export type VersionTuple = [number, number, number, number];

/** 从版本号或安装包文件名中解析 [major, minor, patch, revision]（支持 0.4.7.1 / 0.4.7+1 / 0.4.5+st.2） */
export function parseVersionTuple(input: string): VersionTuple | null {
  // 安卓包名 0.5.4-5004-arm64-v8a.apk 的纯数字后缀是 versionCode。
  // 升级基线取应用版本，仍识别 .N、+N 和 -st.N 等显式修订号。
  const version = /\.apk(?:[?#]|$)/i.test(input)
    ? input.replace(/(\d+\.\d+\.\d+)-\d+(?=[._-])/, '$1')
    : input;
  const m = version.match(/v?(\d+)\.(\d+)\.(\d+)(?:(?:\.|[+_-](?:st[._-]?)?)(\d+))?/i);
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
  if (t[3] <= 0) return base;
  return /[+._-]st[._-]?\d+/i.test(input) ? `${base}+st.${t[3]}` : `${base}.${t[3]}`;
}

export function formatFileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '—';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

type UpdatePlatform = 'android' | 'windows' | 'linux' | 'macos' | 'unknown';

function updatePlatform(opts: { isAndroid?: boolean; platform?: UpdatePlatform }): UpdatePlatform {
  if (opts.platform) return opts.platform;
  if (opts.isAndroid ?? isAndroid) return 'android';
  const ua = typeof navigator !== 'undefined' ? navigator.userAgent : '';
  if (/Linux|X11/i.test(ua)) return 'linux';
  if (/Macintosh/i.test(ua)) return 'macos';
  if (/Windows/i.test(ua) || opts.isAndroid === false) return 'windows';
  return 'unknown';
}

function channelFor(platform: UpdatePlatform) {
  if (platform === 'android') return 'MoriTavern-Android';
  if (platform === 'windows') return 'MoriTavern-Windows';
  return 'MoriTavern';
}

function matchesPlatform(name: string, platform: UpdatePlatform): boolean {
  const lower = name.toLowerCase();
  if (platform === 'android') return lower.endsWith('.apk');
  if (platform === 'linux') return /\.(appimage|deb|rpm)$/.test(lower)
    || (/linux/.test(lower) && /\.(tar\.(gz|xz|zst)|zip|7z)$/.test(lower));
  if (platform === 'macos') return lower.endsWith('.dmg') || /mac(os)?[-_.].*\.zip$/.test(lower);
  if (platform === 'windows') return !/linux|macos|darwin|android|web[-_]?patch/.test(lower)
    && /\.(zip|7z|exe|msi)$/.test(lower);
  return false;
}

/** 从清单中挑出当前平台版本号最高的安装包 */
export function pickPlatformFile(manifest: OtaChannelManifest, target: UpdatePlatform | boolean): OtaFileEntry | null {
  const pool = (manifest.files && manifest.files.length > 0)
    ? manifest.files
    : manifest.latest
      ? [manifest.latest]
      : [];
  const platform = typeof target === 'boolean' ? (target ? 'android' : 'windows') : target;
  const candidates = pool.filter(f => matchesPlatform(f.name, platform));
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
  platform?: UpdatePlatform;
  fetchImpl?: typeof fetch;
  timeoutMs?: number;
  /** 当前已激活的前端热补丁版本（若有，用于与远端热补丁对比，避免重复提示） */
  activeWebPatchVersion?: string | null;
}

function sameCoreBase(a: VersionTuple, b: VersionTuple): boolean {
  return a[0] === b[0] && a[1] === b[1] && a[2] === b[2];
}

/** 从热补丁清单中挑出与当前主程序核心三段版本一致、且版本号最高的 .zip 补丁 */
export function pickCompatibleWebPatch(
  manifest: OtaChannelManifest,
  baseTuple: VersionTuple,
): OtaFileEntry | null {
  const pool =
    manifest.files && manifest.files.length > 0
      ? manifest.files
      : manifest.latest
        ? [manifest.latest]
        : [];
  let best: OtaFileEntry | null = null;
  let bestVer: VersionTuple | null = null;
  for (const f of pool) {
    if (!f.name.toLowerCase().endsWith('.zip')) continue;
    const t = parseVersionTuple(f.name);
    if (!t || !sameCoreBase(t, baseTuple)) continue;
    if (!bestVer || compareVersionTuples(t, bestVer) > 0) {
      best = f;
      bestVer = t;
    }
  }
  return best;
}

function buildOtaTimeline(
  primary: OtaChannelManifest | null,
  patches: OtaChannelManifest | null,
  platform: UpdatePlatform,
): LiveChangelogEntry[] {
  const out: LiveChangelogEntry[] = [];
  const patchFiles = patches?.files?.length ? patches.files : patches?.latest ? [patches.latest] : [];
  for (const f of patchFiles.slice(0, 6)) {
    out.push({
      id: `patch:${f.sha256 || f.name}`,
      tag: `热补丁 ${formatVersionLabel(f.name)}`,
      title: `${f.name}（${formatFileSize(f.size)}）`,
      date: f.updated_at || '',
      kind: 'patch',
      url: f.url,
    });
  }
  const fullFiles = (primary?.files?.length ? primary.files : primary?.latest ? [primary.latest] : []).filter((f) =>
    matchesPlatform(f.name, platform),
  );
  for (const f of fullFiles.slice(0, 3)) {
    out.push({
      id: `full:${f.sha256 || f.name}`,
      tag: `整包 ${formatVersionLabel(f.name)}`,
      title: `${f.name}（${formatFileSize(f.size)}）`,
      date: f.updated_at || '',
      kind: 'release',
      url: f.url,
    });
  }
  return out.sort((a, b) => b.date.localeCompare(a.date)).slice(0, 8);
}

/** 仅手动触发的实时更新记录拉取：优先读 GitHub 近期提交（含真实改动说明），超时/不可达自动回退 OTA 发版时间线 */
export async function fetchLiveChangelog(opts: {
  isAndroid?: boolean;
  platform?: UpdatePlatform;
  fetchImpl?: typeof fetch;
  timeoutMs?: number;
  fallbackOta?: LiveChangelogEntry[];
} = {}): Promise<{ source: 'github' | 'ota'; items: LiveChangelogEntry[] }> {
  const fetchImpl = opts.fetchImpl ?? fetch;
  const timeoutMs = opts.timeoutMs ?? 4500;
  const ctrl = new AbortController();
  const timer = setTimeout(() => ctrl.abort(), timeoutMs);
  try {
    const res = await fetchImpl(GITHUB_COMMITS_API, {
      method: 'GET',
      cache: 'no-store',
      credentials: 'omit',
      headers: { Accept: 'application/vnd.github+json' },
      signal: ctrl.signal,
    });
    if (res.ok) {
      const rows = (await res.json()) as Array<{
        sha?: string;
        html_url?: string;
        commit?: { message?: string; author?: { date?: string } };
      }>;
      if (Array.isArray(rows) && rows.length > 0) {
        const items: LiveChangelogEntry[] = rows
          .map((r) => {
            const firstLine = (r.commit?.message ?? '').split('\n')[0].trim();
            const iso = r.commit?.author?.date ?? '';
            const date = iso ? iso.slice(0, 16).replace('T', ' ') : '';
            const sha = (r.sha ?? '').slice(0, 7);
            return {
              id: r.sha || firstLine,
              tag: sha || '更新',
              title: firstLine,
              date,
              kind: 'commit' as const,
              url: r.html_url,
            };
          })
          .filter((x) => x.title.length > 0);
        if (items.length > 0) {
          return { source: 'github', items };
        }
      }
    }
  } catch {
    /* GitHub 不可达或超时时静默回退至国内高速 OTA 清单 */
  } finally {
    clearTimeout(timer);
  }

  if (opts.fallbackOta && opts.fallbackOta.length > 0) {
    return { source: 'ota', items: opts.fallbackOta };
  }
  const platform = updatePlatform(opts);
  const primaryChannel = channelFor(platform);
  const [primaryResp, patchResp] = await Promise.all([
    fetchManifest(`${OTA_META_BASE}/${encodeURIComponent(primaryChannel)}.json`, fetchImpl, timeoutMs).catch(() => ({
      ok: false as const,
      status: 0,
    })),
    fetchManifest(`${OTA_META_BASE}/MoriTavern-WebPatch.json`, fetchImpl, timeoutMs).catch(() => ({
      ok: false as const,
      status: 0,
    })),
  ]);
  const otaItems = buildOtaTimeline(
    primaryResp.ok ? primaryResp.data : null,
    patchResp.ok ? patchResp.data : null,
    platform,
  );
  return { source: 'ota', items: otaItems };
}

export async function checkForAppUpdate(
  currentVersion: string,
  opts: CheckUpdateOptions = {},
): Promise<UpdateCheckResult> {
  const platform = updatePlatform(opts);
  const fetchImpl = opts.fetchImpl ?? fetch;
  const timeoutMs = opts.timeoutMs ?? 8000;
  const primaryChannel = channelFor(platform);

  try {
    let channel: string = primaryChannel;
    const [primaryResp, webPatchResp] = await Promise.all([
      fetchManifest(
        `${OTA_META_BASE}/${encodeURIComponent(primaryChannel)}.json`,
        fetchImpl,
        timeoutMs,
      ),
      fetchManifest(`${OTA_META_BASE}/MoriTavern-WebPatch.json`, fetchImpl, timeoutMs).catch(
        () => ({ ok: false as const, status: 404 }),
      ),
    ]);
    let resp = primaryResp;
    if (!resp.ok && resp.status === 404 && channel !== 'MoriTavern') {
      channel = 'MoriTavern';
      resp = await fetchManifest(`${OTA_META_BASE}/MoriTavern.json`, fetchImpl, timeoutMs);
    }
    const picked = resp.ok ? pickPlatformFile(resp.data, platform) : null;
    const baseTuple = parseVersionTuple(currentVersion);
    const patchActiveTuple = opts.activeWebPatchVersion
      ? parseVersionTuple(opts.activeWebPatchVersion)
      : null;
    const effectiveTuple =
      baseTuple && patchActiveTuple && compareVersionTuples(patchActiveTuple, baseTuple) > 0
        ? patchActiveTuple
        : baseTuple;
    const remoteTuple = picked ? parseVersionTuple(picked.name) : null;
    const remoteVersion = picked ? formatVersionLabel(picked.name) : '';

    const recentOta = buildOtaTimeline(resp.ok ? resp.data : null, webPatchResp.ok ? webPatchResp.data : null, platform);

    // 规则 1：整包版本高于当前主程序（说明有 Rust 后端 / 原生壳升级）→ 强制走整包覆盖
    const hasFullUpdate =
      baseTuple !== null && remoteTuple !== null
        ? compareVersionTuples(remoteTuple, baseTuple) > 0
        : false;
    if (picked && hasFullUpdate) {
      return {
        status: 'update-available',
        updateKind: 'full',
        currentVersion,
        remoteVersion,
        file: picked,
        channel,
        recentOta,
      };
    }

    // 规则 2：主程序已是最新整包 → 检查是否存在同基线、更高版本的轻量化前端热补丁（~1.4 MB）
    if (baseTuple && effectiveTuple && webPatchResp.ok) {
      const compatiblePatch = pickCompatibleWebPatch(webPatchResp.data, baseTuple);
      const patchTuple = compatiblePatch ? parseVersionTuple(compatiblePatch.name) : null;
      if (
        compatiblePatch &&
        patchTuple &&
        compareVersionTuples(patchTuple, effectiveTuple) > 0
      ) {
        return {
          status: 'update-available',
          updateKind: 'web-patch',
          currentVersion: opts.activeWebPatchVersion || currentVersion,
          remoteVersion: formatVersionLabel(compatiblePatch.name),
          file: compatiblePatch,
          channel: 'MoriTavern-WebPatch',
          recentOta,
        };
      }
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

    if (!picked) {
      return { status: 'empty', currentVersion, channel, message: '暂无匹配当前系统的整包或可用界面补丁。' };
    }
    return {
      status: 'up-to-date',
      updateKind: 'full',
      currentVersion: opts.activeWebPatchVersion || currentVersion,
      remoteVersion: opts.activeWebPatchVersion
        ? formatVersionLabel(opts.activeWebPatchVersion)
        : remoteVersion,
      file: picked,
      channel,
      recentOta,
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
