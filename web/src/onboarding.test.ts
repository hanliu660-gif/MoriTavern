import { describe, expect, it } from 'vitest';
import {
  OPTIONAL_TUTORIAL,
  ONBOARDING_KEY,
  buildTutorialPlan,
  consumeTutorialLink,
  readOnboarding,
  shouldShowOnboarding,
  writeOnboarding,
  type StorageLike,
} from './onboarding';
import { ABOUT_SECTIONS, STEP_COPY } from './utils/tutorialCopy';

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
  it('仅手动教程链接重开一次，保留其他参数和完成标记', () => {
    const storage = memStorage();
    writeOnboarding(storage);
    let updated = '';
    const consume = (raw: string) => consumeTutorialLink(raw, target => { updated = target; });
    expect(consume('http://localhost/?tutorial=0')).toBe(false);
    expect(updated).toBe('');
    expect(consume('http://localhost/?view=book&tutorial=1#reader')).toBe(true);
    expect(updated).toBe('/?view=book#reader');
    expect(consume('http://localhost' + updated)).toBe(false);
    expect(shouldShowOnboarding(storage)).toBe(false);
  });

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

describe('引导完成标记和教程完整性', () => {
  it('旧存储仅保留完成标记与时间，无效时间不影响判断', () => {
    const old = memStorage({ [ONBOARDING_KEY]: JSON.stringify({
      done: true, preferredMode: 'task', tutorials: ['task'], completedAt: 1,
    }) });
    expect(readOnboarding(old)).toEqual({ version: 1, done: true, completedAt: '' });
  });

  it('写入完成状态可重复，隐私浏览存储禁用时不抛错', () => {
    const s = memStorage();
    writeOnboarding(s, { completedAt: 'time' });
    const before = s.getItem(ONBOARDING_KEY);
    writeOnboarding(s, { completedAt: 'time' });
    expect(s.getItem(ONBOARDING_KEY)).toEqual(before);
    expect(shouldShowOnboarding(s)).toBe(false);
    expect(() => writeOnboarding(throwingStorage)).not.toThrow();
    writeOnboarding(s);
    expect(Date.parse(readOnboarding(s)?.completedAt ?? '')).toBeGreaterThan(0);
  });

  it('教程仅保留酒馆步骤，关于页无孤立或遗漏步骤', () => {
    const steps = buildTutorialPlan();
    expect(steps).toEqual(['r-card', 's-api']);
    expect(OPTIONAL_TUTORIAL).toEqual(['r-preset', 'r-memory', 's-sync']);
    const topics = [...steps, ...OPTIONAL_TUTORIAL];
    expect(topics.map(id => STEP_COPY[id].navLabel)).toEqual([
      '数据与记忆 · 数据与备份 · 导入导出',
      '模型与生成 · 模型与回复',
      '角色与创作 · 预设',
      '数据与记忆 · 记忆与压缩',
      '数据与记忆 · 数据与备份 · 多端同步',
    ]);
    expect(ABOUT_SECTIONS.flatMap(section => section.steps)).toEqual(topics);
    expect(Object.keys(STEP_COPY).sort()).toEqual([...topics].sort());
    for (const id of topics) {
      const copy = STEP_COPY[id];
      expect(copy.title.trim()).not.toBe('');
      expect(copy.lines.length).toBeGreaterThan(0);
      expect(copy.navLabel?.trim()).toBeTruthy();
      expect(copy.nav).toBeDefined();
      expect(copy.lines.join('')).not.toMatch(/任务模式|完整工作台|所有文件权限/);
    }
  });
});
