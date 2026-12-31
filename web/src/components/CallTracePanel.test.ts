import { describe, expect, it, vi } from 'vitest';
import { createSSRApp, h } from 'vue';
import { renderToString } from 'vue/server-renderer';
import { createPinia, setActivePinia, type Pinia } from 'pinia';
import { useAppStore } from '../store';
import CallTracePanel from './CallTracePanel.vue';

// CallTracePanel 冒烟测试:项目无 jsdom / @vue/test-utils,沿用 settingsSections.test.ts 的
// SSR 模式(createSSRApp + renderToString)。SSR 不触发 onMounted/watch,因此面板不会真正
// 发请求;此处只验证「渲染不炸 + 空态文案 + 任务模式调用行/聊天模式推理链渲染」。

// node 环境无 localStorage,而 store 初始化即访问(appMode / callTraceOpen / 脚本授权),补内存桩
const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() { return memStorage.size; },
});

/** 以 pinia 上下文 SSR 渲染面板为 HTML 字符串;setup 可在渲染前预置 store 状态 */
async function render(setup?: (store: ReturnType<typeof useAppStore>) => void): Promise<string> {
  const pinia: Pinia = createPinia();
  setActivePinia(pinia);
  if (setup) setup(useAppStore(pinia));
  const app = createSSRApp({ render: () => h(CallTracePanel) });
  app.use(pinia);
  return renderToString(app);
}

describe('CallTracePanel(调用追踪内容,面板合并后为 AgentPanel「调用情况」tab 组件)', () => {
  it('聊天模式空态:渲染不炸,显示「暂无调用记录」', async () => {
    const html = await render(() => {});
    // 合并后不再自带面板头(「调用情况」标题由 AgentPanel tab 条提供)
    expect(html).not.toContain('sv-agent-panel-head');
    expect(html).toContain('推理链');
    expect(html).toContain('工具调用');
    expect(html).toContain('暂无调用记录');
  });

  it('聊天模式有推理链与工具调用时渲染对应内容', async () => {
    const html = await render((store) => {
      store.agent = {
        phase: 'executing',
        stepText: '正在调用工具',
        detail: '',
        // RPFLOW:draft 事件产出的隐藏草稿(本用例只关心推理链/工具调用渲染)
        draft: '',
        chain: [{ at: 1, text: '规划完成', detail: '3 步' }],
        pendingTool: null,
        toolCalls: [{ name: 'memory_read', input: {}, output: '结果', status: 'done', risk: 'safe' }],
        flowProgress: null,
        retryable: false,
      };
    });
    expect(html).toContain('规划完成');
    expect(html).toContain('memory_read');
    expect(html).toContain('safe');
    expect(html).toContain('完成');
  });

});
