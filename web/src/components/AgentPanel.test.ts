import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createSSRApp, h } from 'vue';
import { renderToString } from 'vue/server-renderer';
import { createPinia, setActivePinia, type Pinia } from 'pinia';
import { useAppStore } from '../store';
import { idleAgent } from '../sseReducer';
import AgentPanel from './AgentPanel.vue';

// AgentPanel 冒烟测试(批次 6.1b 「回退到此处」入口):SSR renderToString 模式
// (无 jsdom,同 settingsSections.test.ts)。只验证按钮渲染条件:
// 写工具成功调用项有按钮 / 读工具没有 / undo_enabled 关时全不渲染。

// node 环境无 localStorage(子 store 初始化即访问),补内存桩
const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() { return memStorage.size; },
});

/** 渲染 AgentPanel(渲染前可经 seed 准备 store 状态) */
async function renderPanel(seed: (store: ReturnType<typeof useAppStore>) => void): Promise<string> {
  const pinia: Pinia = createPinia();
  setActivePinia(pinia);
  useAppStore().openAgentPanel();
  seed(useAppStore());
  const app = createSSRApp({ render: () => h(AgentPanel) });
  app.use(pinia);
  return renderToString(app);
}

beforeEach(() => {
  memStorage.clear();
});

describe('AgentPanel 回退到此处按钮(批次 6.1b;批 D-1 快照绑定)', () => {
  it('写工具成功调用项渲染按钮;读工具调用项不渲染', async () => {
    const html = await renderPanel((store) => {
      store.currentSessionId = 's1';
      store.undoEnabled = true;
      store.agent = {
        ...idleAgent(),
        toolCalls: [
          { name: 'memory_write', input: { path: 'notes.md' }, status: 'done', callId: 'c1', snapshotId: 'snap-1' },
          { name: 'read', input: { path: 'notes.md' }, status: 'done', callId: 'c2' },
        ],
      };
    });
    expect(html).toContain('工具调用(2)');
    expect(html.match(/回退到此处/g), '仅写工具调用项有「回退到此处」').toHaveLength(1);
  });

  it('批 D-1:无绑定快照标识(旧记录)的写工具卡按钮禁用并解释;有绑定则可点', async () => {
    const htmlBound = await renderPanel((store) => {
      store.currentSessionId = 's1';
      store.undoEnabled = true;
      store.agent = {
        ...idleAgent(),
        toolCalls: [{ name: 'memory_write', input: {}, status: 'done', callId: 'c1', snapshotId: 'snap-1' }],
      };
    });
    // 有绑定:按钮存在且不因缺标识禁用(SSR 输出中无 disabled 属性;生成态此时为 false)
    const boundBtn = htmlBound.match(/<button[^>]*>回退到此处<\/button>/)?.[0] ?? '';
    expect(boundBtn, '有绑定快照的按钮应渲染').not.toBe('');
    expect(boundBtn, '有绑定快照的按钮不应禁用').not.toContain('disabled');

    const htmlUnbound = await renderPanel((store) => {
      store.currentSessionId = 's1';
      store.undoEnabled = true;
      store.agent = {
        ...idleAgent(),
        toolCalls: [{ name: 'memory_write', input: {}, status: 'done', callId: 'c2' }],
      };
    });
    // 无绑定:按钮存在但禁用,title 给出原因(旧记录/开关未开——不伪造对应)
    const unboundBtn = htmlUnbound.match(/<button[^>]*>回退到此处<\/button>/)?.[0] ?? '';
    expect(unboundBtn, '无绑定标识仍渲染按钮(禁用+解释,而非隐藏)').not.toBe('');
    expect(unboundBtn).toContain('disabled');
    expect(unboundBtn).toContain('没有绑定回退快照标识');
  });

  it('undo_enabled 关闭或无会话时不渲染按钮', async () => {
    const htmlOff = await renderPanel((store) => {
      store.currentSessionId = 's1';
      store.undoEnabled = false;
      store.agent = {
        ...idleAgent(),
        toolCalls: [{ name: 'memory_write', input: {}, status: 'done', callId: 'c1', snapshotId: 'snap-1' }],
      };
    });
    expect(htmlOff).not.toContain('回退到此处');

    const htmlNoSession = await renderPanel((store) => {
      store.currentSessionId = null;
      store.undoEnabled = true;
      store.agent = {
        ...idleAgent(),
        toolCalls: [{ name: 'memory_write', input: {}, status: 'done', callId: 'c1', snapshotId: 'snap-1' }],
      };
    });
    expect(htmlNoSession).not.toContain('回退到此处');
  });

  it('批 D-1:生成进行中按钮禁用(title 说明先停止生成)', async () => {
    const html = await renderPanel((store) => {
      store.currentSessionId = 's1';
      store.undoEnabled = true;
      store.generating = true;
      store.agent = {
        ...idleAgent(),
        toolCalls: [{ name: 'memory_write', input: {}, status: 'done', callId: 'c1', snapshotId: 'snap-1' }],
      };
    });
    const btn = html.match(/<button[^>]*>回退到此处<\/button>/)?.[0] ?? '';
    expect(btn).toContain('disabled');
    expect(btn).toContain('生成进行中');
  });
});

describe('AgentPanel 合并结构(调用情况收编为内部 tab)', () => {
  it('渲染分区标签页;callTraceOpen 记忆决定默认落 tab', async () => {
    // 默认(false):落在「生成状态」tab
    const htmlAgent = await renderPanel((store) => {
      store.currentSessionId = 's1';
    });
    expect(htmlAgent).toContain('生成状态');
    expect(htmlAgent).toContain('调用记录');
    expect(htmlAgent).toContain('aria-label="排查工具"');

    // callTraceOpen = true:落在「调用情况」tab(aria-pressed 标识)
    const htmlTrace = await renderPanel((store) => {
      store.currentSessionId = 's1';
      store.callTraceOpen = true;
    });
    expect(htmlTrace).toMatch(/data-check="agent"[^>]*aria-pressed="false"[^>]*>\s*生成状态/);
    expect(htmlTrace).toMatch(/data-check="trace"[^>]*aria-pressed="true"[^>]*>\s*调用记录/);
  });

  it('「调用情况」tab 内容(内嵌 CallTracePanel)常驻挂载:酒馆生成调用记录区', async () => {
    const html = await renderPanel(() => {});
    expect(html).toContain('推理链');
    expect(html).toContain('调用记录');
  });
});

describe('AgentPanel 面板开合不再被生成状态锁死', () => {
  it('generating=true 但 agentPanelOpen=false 时面板不展开', async () => {
    const html = await renderPanel((store) => {
      store.currentSessionId = 's1';
      store.generating = true;
      store.agentPanelOpen = false;
    });
    expect(html).toContain('sv-agent-panel');
    expect(html).not.toMatch(/class="sv-agent-panel open"/);
  });

  it('agentPanelOpen=true 时展开(与 generating 无关)', async () => {
    const html = await renderPanel((store) => {
      store.currentSessionId = 's1';
      store.generating = false;
      store.agentPanelOpen = true;
    });
    expect(html).toMatch(/class="sv-agent-panel open"/);
  });

});

describe('AgentPanel 视觉工具缩略图(视觉能力包 D4)', () => {
  it('约定式出参 {text, images} 渲染 /api/images 缩略图;无 images 不渲染该块', async () => {
    const html = await renderPanel((store) => {
      store.agent = {
        ...idleAgent(),
        toolCalls: [
          {
            name: 'generate_image',
            input: { path: 'shot.png' },
            output: {
              text: '已加载图像「shot.png」:400×300,12KB',
              images: [{ id: 'abc.png', name: 'shot.png', mime: 'image/png' }],
            },
            status: 'done',
            callId: 'c1',
          },
          {
            name: 'read',
            input: { path: 'a.md' },
            output: { results: [] },
            status: 'done',
            callId: 'c2',
          },
        ],
      };
    });
    expect(html).toContain('sv-tool-images');
    expect(html).toContain('src="/api/images/abc.png"');
    expect(html).toContain('alt="shot.png"');
    // 普通工具出参不渲染图像块(仅一处)
    expect(html.match(/sv-tool-images/g)).toHaveLength(1);
  });
});

// RPFLOW:draft 事件产出的隐藏草稿只在面板折叠区展示(默认收起 SSR 输出不含正文)
describe('AgentPanel 隐藏草稿折叠区(RPFLOW)', () => {
  it('有草稿时渲染折叠标题(默认收起,正文不输出)', async () => {
    const html = await renderPanel((store) => {
      store.currentSessionId = 's1';
      store.agent = { ...idleAgent(), draft: '第一版草稿正文' };
    });
    expect(html).toContain('草稿(默认隐藏)');
    expect(html).toContain('aria-expanded="false"');
    expect(html).toContain('sv-draft-toggle');
    expect(html, '默认收起:正文不得直接输出').not.toContain('第一版草稿正文');
    expect(html).not.toContain('sv-draft-body');
  });

  it('无草稿(空闲/未进 deep/agent 流程)时不渲染该区块', async () => {
    const html = await renderPanel((store) => {
      store.currentSessionId = 's1';
    });
    expect(html).not.toContain('草稿(默认隐藏)');
    expect(html).not.toContain('sv-draft-toggle');
  });
});
