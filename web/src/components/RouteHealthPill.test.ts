// @vitest-environment happy-dom
import { describe, expect, it, vi, beforeEach } from 'vitest';
import { mount } from '@vue/test-utils';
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
    await wWarn.find('.kd-rh-foot button').trigger('click');
    expect(wWarn.emitted('regenerate')).toBeTruthy();
  });

  it('mounts RouteGuardSection settings controls cleanly', () => {
    const w = mount(RouteGuardSection, { props: { show: true } });
    expect(w.text()).toContain('渠道体检');
    expect(w.text()).toContain('高级实验项');
    expect(w.text()).toContain('保缓存尾部印记');
  });
});
