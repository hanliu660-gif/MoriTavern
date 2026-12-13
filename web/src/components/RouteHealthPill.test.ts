// @vitest-environment happy-dom
import { describe, expect, it, vi, beforeEach } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import RouteHealthPill from './RouteHealthPill.vue';
import RouteGuardSection from './settings/RouteGuardSection.vue';
import {
  extractRouteHealth,
  syncRouteBadgeMode,
  type RouteHealthReport,
} from '../api/routeGuard';

vi.mock('../api/client', () => ({
  BASE: '/api',
  authorizedFetch: vi.fn(async () => ({
    ok: true,
    status: 200,
    json: async () => ({
      config: {
        diagnostics_enabled: true,
        show_badge_mode: 'anomaly_only',
        perturb_mode: 'off',
        isolate_side_requests: true,
      },
    }),
  })),
}));

function mkReport(overrides: Partial<RouteHealthReport> = {}): RouteHealthReport {
  return {
    level: 'v1_verified',
    requested_model: '抗截断-pg-gemini-4-argon',
    response_model: 'gemini-4-argon',
    has_thought_signature: true,
    ttft_ms: 820,
    total_ms: 4200,
    token_chunks: 32,
    content_chars: 280,
    reasoning_chars: 140,
    reasoning_tokens: 90,
    completion_tokens: 210,
    tokens_per_sec: 50,
    non_stream_dump: false,
    finish_reason: 'stop',
    reasons: ['响应模型与硬指纹/流式特征一致'],
    ...overrides,
  };
}

describe('RouteHealthPill & RouteGuardSection', () => {
  beforeEach(() => {
    syncRouteBadgeMode('anomaly_only');
  });

  it('extractRouteHealth validates extra payload safely', () => {
    expect(extractRouteHealth(undefined)).toBeNull();
    expect(extractRouteHealth({})).toBeNull();
    const r = mkReport();
    expect(extractRouteHealth({ route_health: r })?.level).toBe('v1_verified');
  });

  it('hides V1 in anomaly_only mode and reveals V3/V4 with popover & regenerate', async () => {
    const wOk = mount(RouteHealthPill, { props: { report: mkReport() } });
    expect(wOk.find('.kd-rh-pill').exists()).toBe(false);

    syncRouteBadgeMode('always');
    const wAlways = mount(RouteHealthPill, { props: { report: mkReport() } });
    expect(wAlways.find('.kd-rh-pill').text()).toContain('指纹一致');

    syncRouteBadgeMode('anomaly_only');
    const wWarn = mount(RouteHealthPill, {
      props: {
        report: mkReport({
          level: 'v4_mismatch',
          response_model: 'gemini-2.0-flash',
          reasons: ['响应模型不匹配'],
        }),
        canRegenerate: true,
        generating: false,
      },
    });
    const pill = wWarn.find('.kd-rh-pill');
    expect(pill.exists()).toBe(true);
    expect(pill.text()).toContain('疑似换模');
    await pill.trigger('click');
    expect(wWarn.find('.kd-rh-pop').text()).toContain('gemini-2.0-flash');
    expect(wWarn.find('.kd-rh-foot').text()).toContain('复制诊断卡');
    await wWarn.find('.kd-rh-foot .sv-btn.primary').trigger('click');
    expect(wWarn.emitted('regenerate')).toBeTruthy();

    // V3 暗降告警应直接标「疑似暗降」并展示字速
    const wDowngrade = mount(RouteHealthPill, {
      props: {
        report: mkReport({
          level: 'v3_suspect',
          chars_per_sec: 143,
          reasons: ['高阶模型零思考且异常高速输出（143 字/s，首字 5.4s），高度疑似后台暗中降级'],
        }),
      },
    });
    expect(wDowngrade.find('.kd-rh-pill').text()).toContain('疑似暗降');
  });

  it('mounts RouteGuardSection settings controls and one-click PG anti-route preset cleanly', async () => {
    const w = mount(RouteGuardSection, { props: { show: true } });
    expect(w.text()).toContain('渠道体检');
    expect(w.text()).toContain('原生防 PG 路由');
    expect(w.text()).toContain('算力引导头');
    expect(w.text()).toContain('内容脱敏护甲');
    expect(w.text()).toContain('系统词原位降权');
    expect(w.text()).toContain('JSON 传输转义护甲');
    expect(w.text()).toContain('流式无害工具位');
    expect(w.text()).toContain('高级实验项');
    expect(w.text()).toContain('保缓存尾部印记');
    const quickBtn = w.findAll('button').find((b) => b.text().includes('一键开启推荐组合'));
    expect(quickBtn).toBeTruthy();
    await quickBtn!.trigger('click');
    await flushPromises();
    expect(w.text()).toContain('已一键开启并保存原生 PG 防路由推荐组合');
    const { authorizedFetch } = await import('../api/client');
    const putCall = vi
      .mocked(authorizedFetch)
      .mock.calls.find((c) => c[1]?.method === 'PUT');
    expect(putCall).toBeTruthy();
    const sent = JSON.parse(String(putCall![1]?.body)) as { config: Record<string, unknown> };
    expect(sent.config.context_armor).toBe('compact');
    expect(sent.config.wire_json_escape).toBe(false);
    expect(sent.config.session_salt_mode).toBe('fixed');
    expect(sent.config.native_effort_guide).toBe('low');
  });
});
