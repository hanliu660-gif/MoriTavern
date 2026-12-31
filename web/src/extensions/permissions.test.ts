import { expect, it } from 'vitest';
import { CAPABILITIES, type PluginManifest, type RunResult } from './contract';
import { allowsButton, approvalText, assertReply, capabilityLabels } from './permissions';

const demo: PluginManifest = {
  apiVersion: 1, id: 'demo.story', name: '幻灯', version: '1.1.1', minHostVersion: '0.5.5', author: '作者甲',
  types: ['panel'], entry: 'main.js', permissions: ['chat.read', 'ui', 'events'], assets: [], settings: {},
};
const result: RunResult = {
  view: { panels: [], buttons: [], shortcuts: [{ id: 'open', label: '展开' }] },
  revision: 'here', elapsedMs: 2, storage: {}, logs: [], subscriptions: ['message'], actions: [],
};

it('能力都能逐项说明，升级前显示作者变化和新增的能力', () => {
  expect(Object.keys(capabilityLabels).sort()).toEqual([...CAPABILITIES].sort());
  const text = approvalText(demo, { ...demo, author: '作者乙', permissions: ['ui'], version: '1.0.0' });
  for (const part of ['作者甲', '作者乙', '1.0.0', '1.1.1', 'demo.story', '新增', '消息']) expect(text).toContain(part);
});
it('仅接受当前这一代插件声明的面板、按钮和弹窗操作', () => {
  expect(allowsButton(result.view, 'open')).toBe(true);
  expect(allowsButton(result.view, 'missing')).toBe(false);
  const panel = { id: 's', title: 'S', text: '', buttons: [{ id: 'take', label: '取' }] };
  expect(allowsButton(result.view, 'take', panel)).toBe(true);
  expect(allowsButton({ ...result.view, panels: [panel] }, 'take')).toBe(true);
  expect(() => assertReply(demo, result, 'here', 'start')).not.toThrow();
  expect(() => assertReply(demo, result, 'late', 'start')).toThrow();
  expect(() => assertReply({ ...demo, permissions: ['chat.read'] }, result, 'here', 'start')).toThrow();
});
it('真实操作需要当前点击和对应能力，回执不得递归提交或一次提出多项', () => {
  const r: RunResult = { ...result, actions: [{ type: 'chat.draft', text: '你好' }] };
  const mf: PluginManifest = { ...demo, permissions: [...demo.permissions, 'chat.draft'] };
  expect(() => assertReply(demo, r, 'here', 'action')).toThrow();
  expect(() => assertReply(mf, r, 'here', 'action')).not.toThrow();
  expect(() => assertReply(mf, r, 'here', 'result')).toThrow();
  expect(() => assertReply(mf, { ...r, actions: r.actions.concat(r.actions) }, 'here', 'action')).toThrow();
  expect(() => assertReply(mf, { ...r, actions: [{ type: 'unknown' } as never] }, 'here', 'action')).toThrow();
});
