// @vitest-environment jsdom
// ST 一键迁入、7 类原生导出与 3 页签 ImportBundleModal 渲染回归测试
import { describe, expect, it, vi } from 'vitest';
import { createSSRApp } from 'vue';
import { createPinia } from 'pinia';
import { renderToString } from 'vue/server-renderer';

const memStorage = new Map<string, string>();
vi.stubGlobal('localStorage', {
  getItem: (k: string) => memStorage.get(k) ?? null,
  setItem: (k: string, v: string) => void memStorage.set(k, String(v)),
  removeItem: (k: string) => void memStorage.delete(k),
  clear: () => memStorage.clear(),
  key: (i: number) => [...memStorage.keys()][i] ?? null,
  get length() {
    return memStorage.size;
  },
});

vi.mock('../api', async (importOriginal) => {
  const mod = await importOriginal<typeof import('../api')>();
  return {
    ...mod,
    detectLocalStInstalls: vi.fn().mockResolvedValue([]),
    listPresets: vi.fn().mockResolvedValue({ ok: true, active_id: null, presets: [] }),
    listAllSessions: vi.fn().mockResolvedValue([]),
    listCharacters: vi.fn().mockResolvedValue([]),
    listWorldBooks: vi.fn().mockResolvedValue([]),
  };
});

import StMigrateTab from './StMigrateTab.vue';
import StNativeExportPanel from './StNativeExportPanel.vue';
import ImportBundleModal from './ImportBundleModal.vue';

async function renderComp(comp: object): Promise<string> {
  const app = createSSRApp(comp);
  app.use(createPinia());
  return renderToString(app);
}

describe('ST 迁移与双向导出组件渲染', () => {
  it('StMigrateTab 展示只读安全承诺徽章与双来源切换', async () => {
    const html = await renderComp(StMigrateTab);
    expect(html).toContain('本机 SillyTavern 目录');
    expect(html).toContain('官方备份 ZIP');
    expect(html).toContain('绝不读取 secrets.json');
  });

  it('StNativeExportPanel 展示全部 7 类 ST 原生格式导出卡片', async () => {
    const html = await renderComp(StNativeExportPanel);
    expect(html).toContain('角色卡（PNG V2/V3）');
    expect(html).toContain('聊天记录（.jsonl）');
    expect(html).toContain('独立世界书（JSON）');
    expect(html).toContain('ST 原生预设（OpenAI Settings）');
    expect(html).toContain('全局正则（ST 驼峰数组）');
    expect(html).toContain('快速回复（QR v2 JSON）');
    expect(html).toContain('人设面具（Persona JSON）');
  });

  it('ImportBundleModal 渲染现代化 3 页签结构', async () => {
    const html = await renderComp(ImportBundleModal);
    expect(html).toContain('一键迁入 ST');
    expect(html).toContain('文件拖拽导入');
    expect(html).toContain('导出（Kedai + ST）');
  });
});
