// scriptPrivilege.ts — 高权限脚本写入独立安全开关（默认关闭）。
// 与逐卡 JS 授权独立：即使用户授权某张角色卡运行界面脚本，也必须额外显式开启本开关，
// 才允许脚本改写/新增/删除历史消息、创建/修改世界书正文或调用宿主代理的 generateRaw。

export const HIGH_PRIVILEGE_SCRIPTS_KEY = 'kedai.high-privilege-scripts.v1';

export interface PrivilegeStorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

function defaultStorage(): PrivilegeStorageLike | null {
  try {
    return typeof localStorage !== 'undefined' ? localStorage : null;
  } catch {
    return null;
  }
}

/** 读取「高权限脚本写入」开关状态（默认 false）。 */
export function isHighPrivilegeScriptsEnabled(storage: PrivilegeStorageLike | null = defaultStorage()): boolean {
  if (!storage) return false;
  try {
    return storage.getItem(HIGH_PRIVILEGE_SCRIPTS_KEY) === 'true';
  } catch {
    return false;
  }
}

/** 写入「高权限脚本写入」开关状态。 */
export function setHighPrivilegeScriptsEnabled(
  enabled: boolean,
  storage: PrivilegeStorageLike | null = defaultStorage(),
): boolean {
  const next = Boolean(enabled);
  if (storage) {
    try {
      storage.setItem(HIGH_PRIVILEGE_SCRIPTS_KEY, next ? 'true' : 'false');
    } catch {
      /* 忽略存储异常 */
    }
  }
  return next;
}
