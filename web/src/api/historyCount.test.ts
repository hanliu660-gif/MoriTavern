import { expect, it } from 'vitest';
import { rememberHistoryCount, takeHistoryCount } from './historyCount';

const response = { count_snapshot: '0123456789abcdef' };
const rows = () => [{ role: 'user', content: '甲' }, { role: 'assistant', content: '乙' }];

it('只有原数组可消费一次历史计数引用，旧服务和错误格式按原文处理', () => {
  const source = rows();
  for (const old of [undefined, {}, { count_snapshot: 42 }, { count_snapshot: 'xyz' }, { count_snapshot: '1'.repeat(17) }]) {
    rememberHistoryCount(source, 's', old);
    expect(takeHistoryCount(source)).toBeUndefined();
  }
  rememberHistoryCount(source, 's', response);
  expect(takeHistoryCount([...source])).toBeUndefined();
  expect(takeHistoryCount(source)).toEqual({ session_id: 's', snapshot: response.count_snapshot });
  expect(takeHistoryCount(source)).toBeUndefined();
});

it('原地增删、换序、换角色、改字和新增工具调用均使引用失效', () => {
  const edits: ((v: ReturnType<typeof rows>) => void)[] = [
    a => a.push(a[0]), a => a.pop(), a => a.reverse(), a => { a[1].role = 'system'; },
    a => { a[0].content = '变'; }, a => Object.assign(a[0], { tool_calls: [] }),
    a => Object.assign(a[1], { reasoning_content: '新内容' }),
  ];
  for (const edit of edits) {
    const source = rows();
    rememberHistoryCount(source, 's', response);
    edit(source);
    expect(takeHistoryCount(source)).toBeUndefined();
  }
});
