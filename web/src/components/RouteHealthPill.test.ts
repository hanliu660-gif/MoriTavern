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

  it('查看与刷新只读诊断、展开规则和重置草稿都不写设置', async () => {
    const { authorizedFetch } = await import('../api/client');
    vi.mocked(authorizedFetch).mockClear();
    const w = mount(RouteGuardSection);
    await flushPromises();
    expect(w.text()).toContain('只读诊断');
    expect(w.text()).not.toContain('一键开启');
    await w.get('[data-refresh]').trigger('click');
    await flushPromises();
    await w.get('[data-rules]').trigger('click');
    await w.get('[data-reset]').trigger('click');
    const writes = () => vi.mocked(authorizedFetch).mock.calls.filter(c => c[1]?.method === 'PUT');
    expect(writes()).toHaveLength(0);
    await w.get('[data-apply]').trigger('click');
    await flushPromises();
    expect(writes()).toHaveLength(1);
    expect(JSON.parse(String(writes()[0][1]?.body)).config).toMatchObject({
      context_armor: 'off', session_salt_mode: 'off', diagnostics_enabled: true,
    });
  });

  it('单独保存诊断偏好不会同时提交规则草稿', async () => {
    const { authorizedFetch } = await import('../api/client');
    vi.mocked(authorizedFetch).mockClear();
    const w = mount(RouteGuardSection);
    await flushPromises();
    await w.get('[data-rules]').trigger('click');
    await w.get('.kd-rg-group select').setValue('fixed');
    await w.get('input[type=checkbox]').setValue(false);
    await w.get('[data-save-diagnostics]').trigger('click');
    await flushPromises();
    const put = vi.mocked(authorizedFetch).mock.calls.find(c => c[1]?.method === 'PUT');
    expect(JSON.parse(String(put?.[1]?.body)).config).toMatchObject({
      diagnostics_enabled: false, session_salt_mode: 'off',
    });
    expect(w.get<HTMLSelectElement>('.kd-rg-group select').element.value).toBe('fixed');
  });
});
