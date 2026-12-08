// 角色档案中心格式化工具函数（纯函数，无副作用，便于单测）

export function avatarFileName(avatarPath: string | null | undefined): string {
  if (!avatarPath) return '';
  return avatarPath.split(/[\\/]/).pop() ?? '';
}

export function formatPlaytime(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds || 0));
  if (s === 0) return '尚无记录';
  if (s < 60) return '不足1分钟';
  const totalMin = Math.round(s / 60);
  if (totalMin < 60) return `${totalMin}分钟`;
  const hours = Math.floor(totalMin / 60);
  const mins = totalMin % 60;
  return mins > 0 ? `${hours}小时${mins}分` : `${hours}小时`;
}

export function formatWordCount(chars: number): string {
  const n = Math.max(0, Math.floor(chars || 0));
  if (n >= 100_000) return `${Math.round(n / 10_000)}万字`;
  if (n >= 10_000) return `${(n / 10_000).toFixed(1)}万字`;
  return `${n.toLocaleString('zh-CN')}字`;
}

export function formatWordCountCompact(chars: number): string {
  const n = Math.max(0, Math.floor(chars || 0));
  if (n >= 10_000) return `${(n / 10_000).toFixed(1)}万字`;
  return `${n.toLocaleString('zh-CN')}字`;
}

export function formatStorageBytes(bytes: number): string {
  const b = Math.max(0, Number(bytes) || 0);
  if (b < 1024) return `${Math.round(b)} B`;
  const kb = b / 1024;
  if (kb < 1024) return `${kb >= 100 ? Math.round(kb) : kb.toFixed(1)} KB`;
  const mb = kb / 1024;
  return `${mb.toFixed(1)} MB`;
}

export function formatRelativeTime(iso: string | null | undefined, nowMs = Date.now()): string {
  if (!iso) return '尚未开聊';
  const ts = Date.parse(iso);
  if (Number.isNaN(ts)) return '';
  const diffSec = Math.max(0, Math.floor((nowMs - ts) / 1000));
  if (diffSec < 60) return '刚刚';
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${diffMin} 分钟前`;
  const diffHour = Math.floor(diffMin / 60);
  if (diffHour < 24) return `${diffHour} 小时前`;
  const diffDay = Math.floor(diffHour / 24);
  if (diffDay < 30) return `${diffDay} 天前`;
  const d = new Date(ts);
  return d.toLocaleDateString('zh-CN', { year: 'numeric', month: 'numeric', day: 'numeric' });
}
