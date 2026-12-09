// tavernInjectedPrompts.ts — L1 会话级动态注入提示词注册表（injectPrompts / uninjectPrompts，供 chat store 与三运行时共享）。
import type { InjectedPromptWire } from './tavernRuntimeTypes';

export interface InjectedPromptRecord extends InjectedPromptWire {
  once?: boolean;
  ownerKey?: string;
}

const store = new Map<string, InjectedPromptRecord>();
let seq = 0;

function normRole(role: unknown): 'system' | 'user' | 'assistant' {
  return role === 'user' || role === 'assistant' ? role : 'system';
}

export function injectHostPrompts(
  prompts: readonly Partial<InjectedPromptRecord>[],
  opts?: { once?: boolean; ownerKey?: string },
): { ids: string[]; uninject: () => void } {
  const ids: string[] = [];
  for (const raw of prompts) {
    if (!raw || typeof raw !== 'object') continue;
    const id = typeof raw.id === 'string' && raw.id.trim() ? raw.id.trim() : `inj_${++seq}_${Date.now()}`;
    const depth = typeof raw.depth === 'number' && Number.isFinite(raw.depth) ? Math.max(0, Math.trunc(raw.depth)) : 0;
    const order = typeof raw.order === 'number' && Number.isFinite(raw.order) ? Math.trunc(raw.order) : 100;
    store.set(id, {
      id,
      content: typeof raw.content === 'string' ? raw.content : String(raw.content ?? ''),
      role: normRole(raw.role),
      position: typeof raw.position === 'string' && raw.position ? raw.position : 'in_chat',
      depth,
      order,
      should_scan: Boolean(raw.should_scan),
      once: Boolean(opts?.once ?? raw.once),
      ownerKey: opts?.ownerKey ?? raw.ownerKey,
    });
    ids.push(id);
  }
  let removed = false;
  return {
    ids,
    uninject: () => {
      if (removed) return;
      removed = true;
      uninjectHostPrompts(ids);
    },
  };
}

export function uninjectHostPrompts(ids: readonly string[]): void {
  for (const id of ids) {
    if (typeof id === 'string' && id) store.delete(id);
  }
}

export function clearOwnerInjectedPrompts(ownerKey: string): void {
  if (!ownerKey) return;
  for (const [id, rec] of store) {
    if (rec.ownerKey === ownerKey) store.delete(id);
  }
}

export function pruneOnceInjectedPrompts(): void {
  for (const [id, rec] of store) {
    if (rec.once) store.delete(id);
  }
}

export function clearAllInjectedPrompts(): void {
  store.clear();
}

export function listInjectedPrompts(): InjectedPromptRecord[] {
  return Array.from(store.values()).map((r) => ({ ...r }));
}

export function getActiveInjectedPromptsPayload(): InjectedPromptWire[] {
  const out: InjectedPromptWire[] = [];
  for (const r of store.values()) {
    if (r.position === 'none' || !r.content) continue;
    out.push({
      id: r.id,
      content: r.content,
      role: r.role,
      position: r.position,
      depth: r.depth,
      order: r.order,
      should_scan: r.should_scan,
    });
  }
  return out;
}
