// @vitest-environment happy-dom
import { createPinia, setActivePinia } from 'pinia';
import { effectScope, nextTick } from 'vue';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { useAppStore } from '../../store';
import { isDark, paletteId } from '../../theme';
import type { PluginEvent } from '../contract';
import { bindPluginEvents } from './events';

const events: PluginEvent[] = [];
const palette = paletteId.value;
let stop: (() => void) | undefined;
beforeEach(() => {
  setActivePinia(createPinia());
  const store = useAppStore();
  store.currentSessionId = 'first';
  store.currentCharacterId = 'one';
  store.messages = [{ id: 11, role: 'assistant', content: '开场', extra: {} }];
  isDark.value = false;
  events.length = 0;
});
afterEach(() => {
  stop?.();
  isDark.value = false;
  paletteId.value = palette;
});

it('初始绑定与同内容重载不通知。流式输出和重新读历史后只通知一次，不夹带消息或会话内容', async () => {
  const store = useAppStore();
  stop = bindPluginEvents(event => events.push(event));
  store.messages = [...store.messages];
  await nextTick();
  store.generating = true;
  store.messages.push({ id: -10, role: 'user', content: '继续', extra: {} });
  store.messages.push({ id: -11, role: 'assistant', content: '未', streaming: true, extra: {} });
  for (let step = 0; step < 10; step++) {
    store.messages[2].content += String(step);
    await nextTick();
  }
  store.generating = false;
  store.loadingHistory = true;
  await nextTick();
  expect(events).toEqual([]);
  store.messages = [
    store.messages[0],
    { id: 12, role: 'user', content: '继续', extra: {} },
    { id: 13, role: 'assistant', content: '继续了', extra: {} },
  ];
  store.loadingHistory = false;
  await nextTick();
  store.messages = store.messages.map(m => ({ ...m }));
  await nextTick();
  expect(events).toEqual([{ type: 'message' }]);
});

it('编辑或删除按正文通知，重选开场按新会话代次绑定。临时行和纯渲染不触发', async () => {
  const store = useAppStore();
  stop = bindPluginEvents(event => events.push(event));
  store.messages.push({ id: -12, role: 'user', content: '待受理', extra: {} });
  store.messages[0].content_display = '仅渲染';
  await nextTick();
  store.messages.pop();
  await nextTick();
  expect(events).toEqual([]);
  store.messages[0].content = '新内容';
  await nextTick();
  store.chatRevision++;
  store.messages = [{ id: 32, role: 'assistant', content: '新开场', extra: {} }];
  await nextTick();
  store.messages = [];
  await nextTick();
  expect(events.map(e => e.type)).toEqual(['message', 'session', 'message']);
});

it('切卡和换会话仅在历史有效后上报，加载失败和中间的空选择不冒充消息变化', async () => {
  const store = useAppStore();
  stop = bindPluginEvents(event => events.push(event));
  const rev = store.beginCharacterSelection();
  store.currentCharacterId = 'two';
  await nextTick();
  store.finishCharacterSelection(rev, '模拟加载失败');
  await nextTick();
  expect(events).toEqual([]);
  const again = store.beginCharacterSelection();
  store.currentCharacterId = 'three';
  store.currentSessionId = 'second';
  store.messages = [{ id: 25, role: 'assistant', content: '新会话', extra: {} }];
  store.finishCharacterSelection(again);
  await nextTick();
  expect(events).toEqual([{ type: 'character' }, { type: 'session' }]);
  store.currentSessionId = 'third';
  store.messages = [];
  await nextTick();
  expect(events.at(-1)).toEqual({ type: 'session' });
  expect(events).toHaveLength(3);
});

it('同时调整皮肤与明暗合并一次，单独换皮肤也上报。释放后连排队中的事件也不再投递', async () => {
  const store = useAppStore();
  stop = bindPluginEvents(event => events.push(event));
  isDark.value = true;
  paletteId.value = 'first-night';
  await nextTick();
  paletteId.value = 'second-night';
  await nextTick();
  isDark.value = false;
  store.currentSessionId = 'third';
  stop();
  await nextTick();
  expect(events).toEqual([{ type: 'theme', text: 'dark' }, { type: 'theme', text: 'dark' }]);
});

it('在途中挂载先以有效历史为基准，卸载父组件也会自动解绑', async () => {
  const store = useAppStore();
  store.loadingHistory = true;
  const scope = effectScope();
  scope.run(() => { stop = bindPluginEvents(event => events.push(event)); });
  store.messages = [{ id: 52, role: 'user', content: '已有内容', extra: {} }];
  store.loadingHistory = false;
  await nextTick();
  expect(events).toEqual([]);
  isDark.value = true;
  await nextTick();
  scope.stop();
  store.messages = [];
  isDark.value = false;
  await nextTick();
  expect(events).toEqual([{ type: 'theme', text: 'dark' }]);
});


it('同一会话编号换代、重载期间暂空以及失败后回到原编号，各自只重绑一次', async () => {
  const store = useAppStore();
  stop = bindPluginEvents(event => events.push(event));
  store.chatRevision++;
  await nextTick();
  expect(events).toEqual([{ type: 'session' }]);
  store.loadingHistory = true;
  store.currentSessionId = null;
  await nextTick();
  store.currentSessionId = 'first';
  store.loadingHistory = false;
  await nextTick();
  expect(events.map(e => e.type)).toEqual(['session', 'session']);
  store.chatLoadFailure = 'history';
  await nextTick();
  store.loadingHistory = true;
  store.chatLoadFailure = null;
  store.messages[0].content = '恢复时读到的正文';
  await nextTick();
  expect(events).toHaveLength(2);
  store.loadingHistory = false;
  await nextTick();
  store.messages = [...store.messages];
  await nextTick();
  expect(events.map(e => e.type)).toEqual(['session', 'session', 'session']);
});

it('正常历史刷新不额外重绑，快速连续切换回原会话仍按最终代次通知', async () => {
  const store = useAppStore();
  stop = bindPluginEvents(event => events.push(event));
  store.loadingHistory = true;
  await nextTick();
  store.loadingHistory = false;
  await nextTick();
  expect(events).toEqual([]);
  store.chatRevision++;
  store.currentSessionId = null;
  store.chatRevision++;
  store.currentSessionId = 'first';
  await nextTick();
  expect(events).toEqual([{ type: 'session' }]);
});
