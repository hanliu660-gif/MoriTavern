import { readFileSync } from 'node:fs';
import { describe, expect, it, vi } from 'vitest';
import { OPTIONAL_TUTORIAL, buildTutorialPlan, ONBOARDING_KEY, readOnboarding, writeOnboarding } from '../../onboarding';
import { exportBundle, getPromptPreview, getSettings, saveSettings } from '../../api/settings';

const request = vi.hoisted(() => vi.fn(async (_path: string, _opts?: RequestInit) => ({})));
vi.mock('../../api/client', () => ({ request, ApiError: Error }));

describe('酒馆设置和引导只有一条路径', () => {
  it('保留早期已完成标记，不再读取或续写偏好模式', () => {
    const values = new Map([[ONBOARDING_KEY, JSON.stringify({
      version: 1, done: true, preferredMode: 'task', tutorials: ['task'], completedAt: '2026',
    })]]);
    const storage = {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => { values.set(key, value); },
    };
    expect(readOnboarding(storage)).toEqual({ version: 1, done: true, completedAt: '2026' });
    writeOnboarding(storage, { completedAt: '2027' });
    expect(JSON.parse(values.get(ONBOARDING_KEY) ?? '{}')).toEqual({ version: 1, done: true, completedAt: '2027' });
    expect(buildTutorialPlan()).toEqual(['r-card', 's-api']);
    expect(OPTIONAL_TUTORIAL).toEqual(['r-preset', 'r-memory', 's-sync']);
  });

  it('旧调用者传入额外参数也不能恢复另一套设置、预览或导出', async () => {
    const settings = {
      model: 'local', connections: [], default_temperature: 0.4, default_top_p: 0.9,
      default_max_tokens: 1024, max_context_tokens: 65536,
    };
    request.mockResolvedValueOnce(settings).mockResolvedValueOnce({ ok: true, settings });
    await Reflect.apply(getSettings, null, ['task']);
    await Reflect.apply(saveSettings, null, [{ default_temperature: 0.4 }, 'task']);
    await Reflect.apply(getPromptPreview, null, ['sess', 'ch', 'task']);
    await Reflect.apply(exportBundle, null, ['task']);
    expect(request.mock.calls.map(([path]) => path)).toEqual([
      '/settings', '/settings', '/settings/prompt-preview?session_id=sess&character_id=ch', '/export/bundle',
    ]);
  });

  it('读写协议保留酒馆参数，同时下线旧执行器和任务投影', () => {
    const files = [
      '../../../../server-rs/src/services/settings_service/mod.rs',
      '../../../../server-rs/src/api/settings/mod.rs',
      '../../api/types/settings.ts',
    ];
    for (const file of files) {
      const source = readFileSync(new URL(file, import.meta.url), 'utf8');
      for (const field of ['agent_system_prompt', 'undo_enabled', 'max_tool_rounds', 'mvu_vars_position', 'literary_bundle_enabled']) {
        expect(source.includes(field), file + ' 应保留 ' + field).toBe(true);
      }
      expect(source.match(/\b(?:AppMode|for_mode|task_tool_policy|task_coding_bundle_enabled|mcp_servers|authorization_mode|vision_screenshot_enabled)\b/g), file).toBeNull();
    }
  });
});
