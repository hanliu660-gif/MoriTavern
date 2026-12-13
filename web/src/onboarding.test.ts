// 首启引导机制层单测(纯 node:注入内存 StorageLike,不需要 jsdom)。
// 覆盖四类判定:首启识别、偏好读取、启动模式解析、双模式统一精简步骤表。
import { describe, expect, it } from 'vitest';
import {
  DEFAULT_APP_MODE_KEY,
  ONBOARDING_KEY,
  buildTutorialPlan,
  planBranches,
  readDefaultAppMode,
  readOnboarding,
  resolveLaunchMode,
  shouldShowOnboarding,
  writeDefaultAppMode,
  writeOnboarding,
  type AppMode,
  type StorageLike,
  type TutorialStepId,
} from './onboarding';
import { STEP_COPY } from './utils/tutorialCopy';

/** 内存 StorageLike(测试桩;可预置初始值) */
function memStorage(init: Record<string, string> = {}): StorageLike & { raw: Map<string, string> } {
  const raw = new Map<string, string>(Object.entries(init));
  return {
    raw,
    getItem: (k) => raw.get(k) ?? null,
    setItem: (k, v) => void raw.set(k, v),
  };
}

/** 会抛的 StorageLike(模拟隐私模式/配额满:读写都不可用) */
const throwingStorage: StorageLike = {
  getItem() { throw new Error('denied'); },
  setItem() { throw new Error('denied'); },
};

describe('首启识别 shouldShowOnboarding', () => {
  it('无键 = 首次使用,需要弹引导', () => {
    expect(shouldShowOnboarding(memStorage())).toBe(true);
  });

  it('已完成(done: true)= 不再弹', () => {
    const s = memStorage({ [ONBOARDING_KEY]: JSON.stringify({ version: 1, done: true, preferredMode: 'task' }) });
    expect(shouldShowOnboarding(s)).toBe(false);
  });

  it('done 为 false / 缺字段 = 未走过,需要弹', () => {
    expect(shouldShowOnboarding(memStorage({ [ONBOARDING_KEY]: JSON.stringify({ done: false }) }))).toBe(true);
    expect(shouldShowOnboarding(memStorage({ [ONBOARDING_KEY]: JSON.stringify({ version: 1 }) }))).toBe(true);
  });

  it('值损坏(非 JSON / 非对象)按未走过处理,只多弹一次', () => {
    expect(shouldShowOnboarding(memStorage({ [ONBOARDING_KEY]: '{不是 JSON' }))).toBe(true);
    expect(shouldShowOnboarding(memStorage({ [ONBOARDING_KEY]: '"字符串"' }))).toBe(true);
  });

  it('存储不可用(getItem 抛)按未走过处理,不抛异常', () => {
    expect(shouldShowOnboarding(throwingStorage)).toBe(true);
  });
});

describe('引导状态读取 readOnboarding', () => {
  it('preferredMode 非法回退 roleplay;tutorials 过滤非法项并保序去重', () => {
    const s = memStorage({
      [ONBOARDING_KEY]: JSON.stringify({
        version: 1,
        done: true,
        preferredMode: 'unknown-mode',
        tutorials: ['task', 'task', 'bogus', 'roleplay'],
        completedAt: '2026-09-27T00:00:00.000Z',
      }),
    });
    expect(readOnboarding(s)).toEqual({
      version: 1,
      done: true,
      preferredMode: 'roleplay',
      tutorials: ['task', 'roleplay'],
      completedAt: '2026-09-27T00:00:00.000Z',
    });
  });

  it('tutorials 非数组时归一为空数组(不抛)', () => {
    const s = memStorage({
      [ONBOARDING_KEY]: JSON.stringify({ version: 1, done: true, preferredMode: 'task', tutorials: 'task' }),
    });
    expect(readOnboarding(s)?.tutorials).toEqual([]);
  });
});

describe('默认模式偏好', () => {
  it('未设 = null(回退粘性记忆)', () => {
    expect(readDefaultAppMode(memStorage())).toBeNull();
  });

  it('值合法时原样读出', () => {
    expect(readDefaultAppMode(memStorage({ [DEFAULT_APP_MODE_KEY]: 'task' }))).toBe('task');
    expect(readDefaultAppMode(memStorage({ [DEFAULT_APP_MODE_KEY]: 'roleplay' }))).toBe('roleplay');
  });

  it('值非法 = null;存储不可用 = null(均不抛)', () => {
    expect(readDefaultAppMode(memStorage({ [DEFAULT_APP_MODE_KEY]: 'TASK' }))).toBeNull();
    expect(readDefaultAppMode(memStorage({ [DEFAULT_APP_MODE_KEY]: '' }))).toBeNull();
    expect(readDefaultAppMode(throwingStorage)).toBeNull();
  });

  it('写入后可读回，传 null 清除回退「记住上次」', () => {
    const s = memStorage();
    writeDefaultAppMode(s, 'task');
    expect(readDefaultAppMode(s)).toBe('task');
    writeDefaultAppMode(s, null);
    expect(readDefaultAppMode(s)).toBeNull();
  });
});

describe('启动模式解析 resolveLaunchMode', () => {
  it('偏好优先于粘性记忆', () => {
    expect(resolveLaunchMode('roleplay', 'task')).toBe('roleplay');
    expect(resolveLaunchMode('task', 'roleplay')).toBe('task');
  });

  it('无偏好时回退粘性记忆的既有语义', () => {
    expect(resolveLaunchMode(null, 'task')).toBe('task');
    expect(resolveLaunchMode(null, 'roleplay')).toBe('roleplay');
  });

  it('无偏好且粘性值缺失/异常 = roleplay', () => {
    expect(resolveLaunchMode(null, null)).toBe('roleplay');
    expect(resolveLaunchMode(null, '')).toBe('roleplay');
    expect(resolveLaunchMode(null, 'bogus')).toBe('roleplay');
  });
});

describe('双模式统一教程步骤表 buildTutorialPlan', () => {
  it('跳过(none) = 空表', () => {
    expect(buildTutorialPlan({ preference: 'roleplay', scope: 'none', isAndroid: false })).toEqual([]);
    expect(buildTutorialPlan({ preference: 'task', scope: 'none', isAndroid: true })).toEqual([]);
  });

  it('角色扮演统一教程 = 5 步(导卡搬家/连模型/预设正则交互卡/记忆与玩法/多端同步)', () => {
    expect(buildTutorialPlan({ preference: 'roleplay', isAndroid: false })).toEqual([
      'r-card',
      's-api',
      'r-preset',
      'r-memory',
      's-sync',
    ]);
  });

  it('任务工作台统一教程 = 4 步(下达目标工作台/连模型/自定义流程与授权/多端同步)', () => {
    const p = buildTutorialPlan({ preference: 'task', isAndroid: false });
    expect(p).toEqual(['t-start', 's-api', 't-flow', 's-sync']);
    expect(p.some((id) => id.startsWith('r-'))).toBe(false);
  });

  it('Android 专属步骤按平台门控(两套各 +1 步 s-android-exec)', () => {
    expect(buildTutorialPlan({ preference: 'roleplay', isAndroid: false })).not.toContain('s-android-exec');
    expect(buildTutorialPlan({ preference: 'roleplay', isAndroid: true })).toContain('s-android-exec');
    expect(buildTutorialPlan({ preference: 'task', isAndroid: true })).toContain('s-android-exec');
  });
});

describe('教程步骤表完整性(TUTSYNC 不变量)', () => {
  const allPlanIds = (): Set<TutorialStepId> => {
    const out = new Set<TutorialStepId>();
    for (const preference of ['roleplay', 'task'] as const) {
      for (const isAndroid of [false, true] as const) {
        for (const id of buildTutorialPlan({ preference, isAndroid })) out.add(id);
      }
    }
    return out;
  };

  it('步数:角色扮演 5 / 任务 4(桌面),Android 各 +1', () => {
    expect(buildTutorialPlan({ preference: 'roleplay', isAndroid: false })).toHaveLength(5);
    expect(buildTutorialPlan({ preference: 'task', isAndroid: false })).toHaveLength(4);
    expect(buildTutorialPlan({ preference: 'roleplay', isAndroid: true })).toHaveLength(6);
    expect(buildTutorialPlan({ preference: 'task', isAndroid: true })).toHaveLength(5);
  });

  it('每条文案都有对应步骤、每个步骤都有文案(无孤儿、无漏写)', () => {
    const ids = allPlanIds();
    const copyIds = Object.keys(STEP_COPY) as TutorialStepId[];
    for (const id of copyIds) expect(ids, `步骤 ${id} 有文案但永远不会被讲到`).toContain(id);
    for (const id of ids) expect(STEP_COPY[id], `步骤 ${id} 缺文案`).toBeTruthy();
    expect(copyIds).toHaveLength(ids.size);
  });

  it('每条文案非空:有标题、至少一句正文', () => {
    for (const [id, c] of Object.entries(STEP_COPY)) {
      expect(c.title.trim(), `${id} 标题为空`).not.toBe('');
      expect(c.lines.length, `${id} 正文为空`).toBeGreaterThan(0);
      for (const line of c.lines) expect(line.trim(), `${id} 有空行`).not.toBe('');
    }
  });

  it('带跳转的步骤必须有 navLabel(浮条与步骤条靠它显示位置)', () => {
    for (const [id, c] of Object.entries(STEP_COPY)) {
      if (c.nav) expect(c.navLabel, `${id} 有 nav 却没有 navLabel`).toBeTruthy();
    }
  });

  it('共同段步骤 id 全部以 s- 开头且在两套教程中顺序固定', () => {
    const rpShared = buildTutorialPlan({ preference: 'roleplay', isAndroid: false }).filter((id) => id.startsWith('s-'));
    const taskShared = buildTutorialPlan({ preference: 'task', isAndroid: false }).filter((id) => id.startsWith('s-'));
    expect(rpShared).toEqual(['s-api', 's-sync']);
    expect(taskShared).toEqual(['s-api', 's-sync']);
  });
});

describe('讲解分支记录 planBranches', () => {
  it('跳过 = 空;走教程 = 对应单模式', () => {
    expect(planBranches('none', 'roleplay')).toEqual([]);
    expect(planBranches('preferred', 'task')).toEqual(['task']);
    expect(planBranches('preferred', 'roleplay')).toEqual(['roleplay']);
  });
});

describe('引导状态写入 writeOnboarding', () => {
  it('写入后即视为已完成', () => {
    const s = memStorage();
    writeOnboarding(s, { preferredMode: 'task', tutorials: ['task'] });
    expect(shouldShowOnboarding(s)).toBe(false);
    expect(readOnboarding(s)?.preferredMode).toBe('task');
  });

  it('tutorials 取并集:重开只讲一条分支不抹掉旧记录', () => {
    const s = memStorage();
    writeOnboarding(s, { preferredMode: 'roleplay', tutorials: ['roleplay', 'task'] });
    writeOnboarding(s, { preferredMode: 'roleplay', tutorials: ['roleplay'] });
    expect(readOnboarding(s)?.tutorials).toEqual(['roleplay', 'task']);
  });

  it('重复写入幂等(同参数两次,结果一致)', () => {
    const s = memStorage();
    writeOnboarding(s, { preferredMode: 'task', tutorials: ['task'], completedAt: '2026-09-27T00:00:00.000Z' });
    const first = s.raw.get(ONBOARDING_KEY);
    writeOnboarding(s, { preferredMode: 'task', tutorials: ['task'], completedAt: '2026-09-27T00:00:00.000Z' });
    expect(s.raw.get(ONBOARDING_KEY)).toBe(first);
  });

  it('存储不可用时静默失败(不抛)', () => {
    expect(() => writeOnboarding(throwingStorage, { preferredMode: 'task', tutorials: [] })).not.toThrow();
    expect(() => writeDefaultAppMode(throwingStorage, 'task')).not.toThrow();
  });

  it('completedAt 缺省时自动补时间戳', () => {
    const s = memStorage();
    writeOnboarding(s, { preferredMode: 'roleplay' as AppMode, tutorials: [] });
    expect(readOnboarding(s)?.completedAt).not.toBe('');
  });
});
