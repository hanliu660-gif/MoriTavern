import { describe, expect, it } from 'vitest';
import { mvuRetryBase, replayMvuRange } from './historyReplay';
import { unwrapStatTree } from './unwrap';

const command = (n: number) => `<UpdateVariable>_.add("hero.hp", ${n});</UpdateVariable>`;
const reply = (content: string, hp?: number, points = 20) => ({
  role: 'assistant', content, extra: hp === undefined ? {} : { mvu: { stat_data: { hero: { hp, points } } } },
});
const user = { role: 'user', content: command(100), extra: {} };
const opening = '<UpdateVariable><initvar>hero: {hp: 8}</initvar>_.add("hero.hp",-2);</UpdateVariable>';
const entries = { '[initvar]': 'hero: {hp: 100, points: 20}' };

describe('从指定消息重演变量', () => {
  it('只处理起点后至目标内的角色指令，不采纳中间快照或重复执行起点指令', () => {
    const messages = [reply(command(-2), 8), user, reply(command(-2), 4), reply(command(-1), 3), reply(command(6), 11)];
    const original = structuredClone(messages);
    const result = replayMvuRange(messages, 0, 3, {});
    expect(unwrapStatTree(result.stat_data)).toEqual({ hero: { hp: 5, points: 20 } });
    expect(unwrapStatTree(replayMvuRange(messages, 0, 2, {}).stat_data)).toEqual({ hero: { hp: 6, points: 20 } });
    expect(messages).toEqual(original);
  });

  it('从开场前开始，先用开场初始值，再补世界书默认值，执行正文指令', () => {
    const messages = [user, reply(opening), reply(command(1))];
    expect(unwrapStatTree(replayMvuRange(messages, -1, 2, entries).stat_data)).toEqual({ hero: { hp: 7, points: 20 } });
  });

  it('重演缺少中间快照的分支，保留起点的结构、初始化记录，忽略其他回复版本', () => {
    const head = { ...reply(''), extra: { mvu: {
      stat_data: { hero: { hp: [8, '起点'] } }, schema: { type: 'object', properties: {}, template: { active: true } },
      initialized_lorebooks: { main: [9] },
    } } };
    const target = { ...reply(command(-1)), extra: { swipe_id: 1, swipes: [command(100), command(-1)] } };
    const result = replayMvuRange([head, reply(command(-2)), target], 0, 2, entries);
    expect(unwrapStatTree(result.stat_data)).toEqual({ hero: { hp: 5 } });
    expect(result.schema?.template).toEqual({ active: true });
    expect(result.initialized_lorebooks).toEqual({ main: [9] });
  });

  it('无正文依据的中间快照变化、无关手动进度均阻止覆盖', () => {
    const head = reply('', 8);
    expect(() => replayMvuRange([head, reply('', 7), reply(command(-1))], 0, 2, {})).toThrow(/快照/);
    expect(() => replayMvuRange([head, reply(command(-2), 6, 21)], 0, 1, {})).toThrow(/快照/);
    expect(() => replayMvuRange([head, reply('普通对话')], 0, 1, {})).toThrow(/指令/);
  });

  it('拒绝无效起点、越界、用户消息和没有可用起点快照的区间', () => {
    const messages = [reply(''), user, reply(command(-1))];
    for (const [start, end] of [[0, 2], [1, 2], [-1, 1], [2, 2], [-1, 3], [-1, 0.5], [-2, 2]]) {
      expect(() => replayMvuRange(messages, start, end, {})).toThrow();
    }
  });

  it('不提交明确失败的 JSON Patch 或无法处理的更新', () => {
    const head = reply('', 8);
    const test = '<UpdateVariable>[{"op":"test","path":"/hero/hp","value":7}]</UpdateVariable>';
    expect(() => replayMvuRange([head, reply(test)], 0, 1, {})).toThrow(/指令/);
    expect(() => replayMvuRange([head, reply('<UpdateVariable>_.bad("x");</UpdateVariable>')], 0, 1, {})).toThrow(/指令/);
  });

  it('没有起点数据时不能把扣减指令当作从零开始，也不能抹去正文没有建立的同级进度', () => {
    expect(() => replayMvuRange([reply(command(-2))], -1, 0, {})).toThrow(/起始变量/);
    const assigned = '<UpdateVariable>_.set("hero.hp", 8);</UpdateVariable>';
    expect(() => replayMvuRange([reply(assigned, 8, 42)], -1, 0, {})).toThrow(/快照/);
    const recovered = replayMvuRange([reply(assigned), reply(command(-2))], -1, 1, {});
    expect(unwrapStatTree(recovered.stat_data)).toEqual({ hero: { hp: 6 } });
  });

  it('不执行思考区中的示例指令，仍能重演后续可见回复', () => {
    const history = [reply('', 8), reply(`<think>${command(-1)}</think>`), reply(command(-2))];
    expect(unwrapStatTree(replayMvuRange(history, 0, 2, {}).stat_data)).toEqual({ hero: { hp: 6, points: 20 } });
  });
});

describe('额外模型重试的基准状态', () => {
  it('从最近快照开始，恢复无快照的中间指令，执行目标正文一次，忽略其原有模型结果', () => {
    const messages = [reply('', 20), reply(command(-3), 8), reply(command(-1)), user, reply(command(-2), 2, 90)];
    const original = structuredClone(messages);
    for (let n = 0; n < 2; n++) {
      const base = mvuRetryBase(messages, 4, {});
      expect(unwrapStatTree(base.stat_data)).toEqual({ hero: { hp: 5, points: 20 } });
      expect(messages).toEqual(original);
    }
  });

  it('没有正文指令时仍可从已有起点重试，不复用旧结果', () => {
    const messages = [reply('', 8), reply('普通回复', 5, 99)];
    expect(unwrapStatTree(mvuRetryBase(messages, 1, {}).stat_data)).toEqual({ hero: { hp: 8, points: 20 } });
    expect(unwrapStatTree(mvuRetryBase([reply(opening)], 0, entries).stat_data)).toEqual({ hero: { hp: 6, points: 20 } });
    expect(() => mvuRetryBase([reply('普通回复', 2)], 0, {})).toThrow();
    expect(() => mvuRetryBase([user], 0, entries)).toThrow();
  });
});
