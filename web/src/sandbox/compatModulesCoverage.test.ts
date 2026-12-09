// compatModulesCoverage.test.ts — Phase 2~5 兼容运行时/样式桥/净化规则各子模块直测
// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import * as domRpcHost from './dom-rpc-host';
import { MVU_INLINE_ENGINE_JS, MVU_SCHEMA_ENGINE_JS } from './mvu-inline-engine';
import { buildChatWorldbookRuntimeJs } from './th-runtime/chat-worldbook';
import { buildDomViewportRuntimeJs } from './th-runtime/dom-viewport';
import { buildEcosystemRuntimeJs } from './th-runtime/ecosystem';
import { buildEventsRuntimeJs } from './th-runtime/events';
import { buildGlobalsUtilRuntimeJs } from './th-runtime/globals-util';
import type { CompatRuntimeMode, UnifiedCompatOptions } from './th-runtime/types';
import { buildVariablesRuntimeJs } from './th-runtime/variables';
import {
  applyHostChatDataAttr,
  cleanupHostStyleBridge,
  upsertHostScopedStyle,
} from '../utils/hostStyleBridge';
import {
  cleanStyleAttrib,
  sanitizeMessageHtml,
  sanitizeVisibleHtml,
} from '../utils/htmlSanitizeRules';

describe('Phase 2~5 兼容子模块契约', () => {
  it('th-runtime 各分片脚本均返回非空可执行片段且类型契约完整', () => {
    const mode: CompatRuntimeMode = 'resource-frame';
    const opts: UnifiedCompatOptions = { mode, channel: 'kedai-resource-frame-v1' };
    expect(opts.mode).toBe('resource-frame');
    expect(buildEventsRuntimeJs()).toContain('eventEmit');
    expect(buildVariablesRuntimeJs()).toContain('getVariables');
    expect(buildChatWorldbookRuntimeJs()).toContain('getChatMessages');
    expect(buildGlobalsUtilRuntimeJs()).toContain('initializeGlobal');
    expect(buildDomViewportRuntimeJs()).toContain('__kdParentProxy');
    expect(buildEcosystemRuntimeJs()).toContain('formatAsTavernRegexedString');
    expect(MVU_INLINE_ENGINE_JS).toContain('__kdMeParseMsg');
    expect(MVU_SCHEMA_ENGINE_JS).toContain('__kdMeSchemas');
  });

  it('hostStyleBridge 与 dom-rpc-host 同源转发并正确管理 #chat 属性与作用域样式', () => {
    expect(domRpcHost.upsertHostScopedStyle).toBe(upsertHostScopedStyle);
    expect(domRpcHost.applyHostChatDataAttr).toBe(applyHostChatDataAttr);
    expect(domRpcHost.cleanupHostStyleBridge).toBe(cleanupHostStyleBridge);

    document.body.innerHTML = '<div id="chat" data-kd-scope="scope-1"></div>';
    const chatEl = document.getElementById('chat');
    if (!chatEl) throw new Error('expected #chat');

    expect(applyHostChatDataAttr(chatEl, 'set', 'data-ag-style', '皇廷金卷')).toBe(true);
    expect(chatEl.getAttribute('data-ag-style')).toBe('皇廷金卷');

    expect(upsertHostScopedStyle(chatEl, 'test-bridge-css', '#chat[data-ag-style] { color: gold; }')).toBe(true);
    expect(chatEl.querySelector('style[data-kd-host-style-id="test-bridge-css"]')).not.toBeNull();

    cleanupHostStyleBridge(chatEl);
    expect(chatEl.querySelector('style[data-kd-host-style-id="test-bridge-css"]')).toBeNull();
  });

  it('htmlSanitizeRules 保留安全内联样式并剔除危险协议与脚本标签', () => {
    const cleaned = cleanStyleAttrib({ style: 'color: #fff; background: url(javascript:alert(1))' });
    expect(cleaned.style).toContain('color');
    expect(cleaned.style).not.toContain('javascript:');
    const visible = sanitizeVisibleHtml('<span style="color: gold">徽章</span><script>alert(1)</script>');
    expect(visible).toContain('徽章');
    expect(visible).not.toContain('<script');
    const msg = sanitizeMessageHtml('<details open><summary>展开</summary><p>内容</p></details>');
    expect(msg).toContain('<details');
    expect(msg).toContain('内容');
  });
});
