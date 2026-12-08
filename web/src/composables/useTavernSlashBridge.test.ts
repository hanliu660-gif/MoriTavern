// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { executeTavernSlash } from './useTavernSlashBridge';
import { registerAudioController } from '../audioController';

describe('useTavernSlashBridge 统一 Slash 宿主桥', () => {
  it('直接执行 UI 指令（/send /setinput /trigger /swipes-go /echo /event-emit /audio*）', async () => {
    const sent: string[] = [];
    const filled: string[] = [];
    const switched: number[] = [];
    const events: Array<{ name: string; args: unknown[] }> = [];
    let pending: string[] = [];

    const audioMock = {
      playAudio: vi.fn(),
      pauseAudio: vi.fn(),
      getAudioList: vi.fn(() => []),
      replaceAudioList: vi.fn(),
      appendAudioList: vi.fn(),
      getAudioSettings: vi.fn(() => ({ enabled: true, mode: 'repeat_all' as const, muted: false, volume: 50 })),
      setAudioSettings: vi.fn(),
      getCurrentAudio: vi.fn(() => ({ src: '', title: '', playing: false, progress: 0 })),
    };
    registerAudioController(audioMock);

    try {
      const baseOpts = {
        getGreetings: () => ['g0', 'g1', 'g2'],
        getMessages: () => [{ role: 'assistant', content: 'g0' }],
        getPendingTexts: () => pending,
        setPendingTexts: (t: string[]) => { pending = t; },
        onCardSend: (t: string) => { sent.push(t); },
        onCardFill: (t: string) => { filled.push(t); },
        onSwitchGreeting: (i: number) => { switched.push(i); },
        onEmitEvent: (name: string, args: unknown[]) => { events.push({ name, args }); },
      };

      const r1 = await executeTavernSlash('/send name="A" 你好世界 | /trigger', baseOpts);
      expect(r1.ok).toBe(true);
      expect(sent).toEqual(['你好世界']);

      const r2 = await executeTavernSlash('/setinput 草稿文本', baseOpts);
      expect(r2.ok).toBe(true);
      expect(r2.pipe).toBe('草稿文本');
      expect(filled).toEqual(['草稿文本']);

      const r3 = await executeTavernSlash('/swipes-go 2', baseOpts);
      expect(r3.ok).toBe(true);
      expect(switched).toEqual([2]);

      const r4 = await executeTavernSlash('/event-emit hero_moved 10 true {"zone":"forest"}', baseOpts);
      expect(r4.ok).toBe(true);
      expect(events).toEqual([{ name: 'hero_moved', args: [10, true, { zone: 'forest' }] }]);

      const r5 = await executeTavernSlash('/audioplay type=bgm https://a.test/1.mp3 | /audiomode type=bgm shuffle', baseOpts);
      expect(r5.ok).toBe(true);
      expect(audioMock.playAudio).toHaveBeenCalledWith('bgm', { url: 'https://a.test/1.mp3' });
      expect(audioMock.setAudioSettings).toHaveBeenCalledWith('bgm', { mode: 'shuffle' });
    } finally {
      registerAudioController(null);
    }
  });

  it('将 STscript 变量与控制流指令委托给后端 POST /api/sessions/:id/slash 并返回真实 pipe', async () => {
    const events: Array<{ name: string; args: unknown[] }> = [];
    const varChanges: Array<Record<string, unknown>> = [];
    const executeRemoteSlash = vi.fn(async (sid: string, script: string, pipe?: string) => ({
      ok: true,
      pipe: `${sid}:${script}:${pipe ?? ''}:105`,
      outputs: ['105'],
      events: [{ name: 'st_custom', args: [105] }],
      variables_changed: true,
      session_vars: { hp: 105 },
    }));

    const res = await executeTavernSlash('/setvar key=hp 100 | /addvar key=hp 5 | /getvar hp', {
      getSessionId: () => 'sess-42',
      executeRemoteSlash,
      onEmitEvent: (name, args) => events.push({ name, args }),
      onVariablesChanged: (v) => varChanges.push(v),
    });

    expect(res.ok).toBe(true);
    expect(executeRemoteSlash).toHaveBeenCalledTimes(1);
    expect(executeRemoteSlash).toHaveBeenCalledWith('sess-42', '/setvar key=hp 100 | /addvar key=hp 5 | /getvar hp', '');
    expect(res.pipe).toContain('105');
    expect(events).toEqual([{ name: 'st_custom', args: [105] }]);
    expect(varChanges).toEqual([{ session_vars: { hp: 105 }, global_vars: undefined }]);

    // 控制流块整体委托后端
    const cfRes = await executeTavernSlash('/if left=1 rule=eq right=1 {: /pass yes :}', {
      getSessionId: () => 'sess-42',
      executeRemoteSlash,
    });
    expect(cfRes.ok).toBe(true);
    expect(executeRemoteSlash).toHaveBeenCalledTimes(2);
  });

  it('未实现的未知指令返回显式错误，无会话时变量指令优雅降级不阻断后续 UI 管道', async () => {
    const switched: number[] = [];
    const mixed = await executeTavernSlash('/setvar key=route 1 | /swipes-go 1', {
      getSessionId: () => null,
      onSwitchGreeting: (i) => { switched.push(i); },
    });
    expect(mixed.ok).toBe(true);
    expect(switched).toEqual([1]);

    const bad = await executeTavernSlash('/totally-unknown-cmd foo');
    expect(bad.ok).toBe(false);
    expect(bad.error).toContain('未实现该指令');
  });
});
