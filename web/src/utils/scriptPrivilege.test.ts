import { describe, expect, it } from 'vitest';
import {
  HIGH_PRIVILEGE_SCRIPTS_KEY,
  isHighPrivilegeScriptsEnabled,
  setHighPrivilegeScriptsEnabled,
} from './scriptPrivilege';

function makeMemStorage() {
  const map = new Map<string, string>();
  return {
    getItem: (k: string) => map.get(k) ?? null,
    setItem: (k: string, v: string) => {
      map.set(k, v);
    },
  };
}

describe('scriptPrivilege 高权限脚本开关', () => {
  it('默认关闭且开关切换可持久化', () => {
    const store = makeMemStorage();
    expect(isHighPrivilegeScriptsEnabled(store)).toBe(false);
    expect(setHighPrivilegeScriptsEnabled(true, store)).toBe(true);
    expect(store.getItem(HIGH_PRIVILEGE_SCRIPTS_KEY)).toBe('true');
    expect(isHighPrivilegeScriptsEnabled(store)).toBe(true);
    expect(setHighPrivilegeScriptsEnabled(false, store)).toBe(false);
    expect(isHighPrivilegeScriptsEnabled(store)).toBe(false);
  });

  it('无 storage 时安全回退为关闭', () => {
    expect(isHighPrivilegeScriptsEnabled(null)).toBe(false);
    expect(setHighPrivilegeScriptsEnabled(true, null)).toBe(true);
  });
});
