import type { StudioSource, StudioTurn } from '../studio-contract';
import { checkFileSet } from './files';

export interface Work extends StudioSource {
  instruction: string;
  history: StudioTurn[];
}

export interface DraftVersion { revision: number; label: string; time: number }
export interface DraftHead {
  id: string;
  library: string;
  name: string;
  revision: number;
  time: number;
  versions: DraftVersion[];
}

export const VERSION_LIMIT = 10;
const DATABASE = 'mori-plugin-studio-v1';

export class DraftConflict extends Error {
  constructor() {
    super('这个草稿已在别处更改或删除。请另存副本，再打开原稿核对。');
  }
}

function open(factory?: IDBFactory): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const engine = factory ?? globalThis.indexedDB;
    if (!engine) return reject(new Error('当前环境不支持本机草稿存储。'));
    const req = engine.open(DATABASE, 1);
    let blocked = false;
    req.onupgradeneeded = () => {
      const heads = req.result.createObjectStore('projects', { keyPath: ['library', 'id'] });
      heads.createIndex('library', 'library');
      req.result.createObjectStore('versions');
    };
    req.onerror = () => reject(new Error('无法打开草稿库，请检查本机存储是否可用。'));
    req.onblocked = () => {
      blocked = true;
      reject(new Error('其他窗口正在使用草稿库，请关闭后重试。'));
    };
    req.onsuccess = () => {
      if (blocked) req.result.close();
      else resolve(req.result);
    };
  });
}

function validateWork(work: Work): void {
  if (!work || typeof work.name !== 'string' || !work.name.trim() || work.name.length > 100) {
    throw new Error('草稿名称请填写 1 到 100 个字符。');
  }
  checkFileSet(work.files);
  if (typeof work.instruction !== 'string' || work.instruction.length > 4000 || !Array.isArray(work.history)
      || work.history.length > 6 || work.history.some(t => !['user', 'assistant'].includes(t.role)
        || typeof t.text !== 'string' || t.text.length > 4000)) {
    throw new Error('草稿中的制作说明过长或格式无效。');
  }
}

type Operation<T> = (tx: IDBTransaction, complete: (result: T) => void, abort: (e: unknown) => void) => void;

/** 文件、历史和指向最新版本的目录都必须在同一事务提交后才能显示为已保存。 */
async function transact<T>(factory: IDBFactory | undefined, mode: IDBTransactionMode, action: Operation<T>): Promise<T> {
  const db = await open(factory);
  try {
    return await new Promise<T>((resolve, reject) => {
      const tx = db.transaction(['projects', 'versions'], mode);
      let output: T;
      let failure: unknown;
      const abort = (problem: unknown) => {
        failure = problem;
        tx.abort();
      };
      tx.oncomplete = () => resolve(output);
      tx.onabort = () => reject(failure ?? new Error(tx.error?.name === 'QuotaExceededError'
        ? '本机空间不足，草稿未保存。请清理空间后重试。'
        : '草稿库操作失败。请检查存储权限和剩余空间。'));
      try { action(tx, result => { output = result; }, abort); }
      catch (e) { abort(e); }
    });
  } finally {
    db.close();
  }
}

export function draftBook(library: string, factory?: IDBFactory) {
  if (!library) throw new Error('缺少当前资料库标识。');
  function change(
    id: string, expected: number | null, edit: (tx: IDBTransaction, old: DraftHead | undefined) => DraftHead | null,
  ): Promise<DraftHead | null> {
    return transact(factory, 'readwrite', (tx, complete, abort) => {
      const projects = tx.objectStore('projects');
      const req = projects.get([library, id]);
      req.onsuccess = () => {
        try {
          const old: DraftHead | undefined = req.result;
          if ((old?.revision ?? null) !== expected) throw new DraftConflict();
          const head = edit(tx, old);
          if (head) projects.put(head);
          else projects.delete([library, id]);
          complete(head);
        } catch (e) { abort(e); }
      };
    });
  }

  return {
    list(): Promise<DraftHead[]> {
      return transact(factory, 'readonly', (tx, complete) => {
        const req = tx.objectStore('projects').index('library').getAll(library);
        req.onsuccess = () => {
          const heads: DraftHead[] = req.result;
          complete(heads.sort((a, b) => b.time - a.time));
        };
      });
    },

    load(id: string, version?: number): Promise<{ head: DraftHead; work: Work }> {
      return transact(factory, 'readonly', (tx, complete, abort) => {
        const req = tx.objectStore('projects').get([library, id]);
        req.onsuccess = () => {
          const head: DraftHead | undefined = req.result;
          if (!head) return abort(new Error('未找到这个草稿，请刷新草稿列表。'));
          const revision = version ?? head.revision;
          if (!head.versions.some(v => v.revision === revision)) return abort(new Error('此版本已不在保留范围。'));
          const v = tx.objectStore('versions').get([library, id, revision]);
          v.onsuccess = () => {
            try {
              const work: Work = v.result;
              validateWork(work);
              complete({ head, work });
            } catch (e) { abort(e); }
          };
        };
      });
    },

    async save(id: string, expected: number | null, work: Work, label: string, before?: Work): Promise<DraftHead> {
      validateWork(work);
      if (before) validateWork(before);
      const head = await change(id, expected, (tx, old) => {
        const contents = tx.objectStore('versions');
        let revision = old?.revision ?? 0;
        const versions = [...(old?.versions ?? [])];
        const time = Date.now();
        function saveVersion(value: Work, note: string) {
          revision++;
          contents.add(value, [library, id, revision]);
          versions.unshift({ revision, time, label: note });
        }
        if (before) saveVersion(before, '采纳前');
        saveVersion(work, label);
        for (const drop of versions.splice(VERSION_LIMIT)) contents.delete([library, id, drop.revision]);
        return { id, library, revision, name: work.name, time, versions };
      });
      if (!head) throw new Error('草稿未保存，请重试。');
      return head;
    },

    async remove(id: string, expected: number): Promise<void> {
      await change(id, expected, (tx, old) => {
        for (const version of old?.versions ?? []) tx.objectStore('versions').delete([library, id, version.revision]);
        return null;
      });
    },
  };
}
