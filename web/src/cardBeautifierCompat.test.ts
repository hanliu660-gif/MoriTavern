// @vitest-environment happy-dom
// 现代酒馆美化卡（V1.0.png 多风格卷轴 + 嵌套选项正则 + 开场 JSONPatch + hostDoc CSS 桥）端到端回归测试
import { describe, expect, it } from 'vitest';
import type { RegexScript } from './api';
import { renderScopedScripts } from './render';
import { replayMvuVariables } from './mvu/mvuStore';
import { unwrapStatTree } from './mvu/unwrap';
import { applyJq, cleanupHostScriptAttrs } from './sandbox/dom-rpc';
import { getRuntimeCompatScript } from './sandbox/boot/runtime-compat';

function makeRegex(partial: Partial<RegexScript>): RegexScript {
  return {
    id: 'r',
    script_name: 'r',
    find_regex: '',
    replace_string: '',
    enabled: true,
    trim_strings: [],
    placement: [2],
    markdown_only: true,
    prompt_only: false,
    substitute_regex: 0,
    min_depth: null,
    max_depth: null,
    ...partial,
  };
}

describe('酒馆现代美化卡完整兼容回归（嵌套正则 / 正文 Markdown / 开场 JSONPatch / hostDoc 样式桥）', () => {
  it('支持外层 <choices> 嵌套内层 <choice> 正则、<content> 内安全 Markdown 与卷轴锚点包装，且坚守 F-P0-4 安全边界', () => {
    const scripts: RegexScript[] = [
      makeRegex({
        id: 'scene',
        find_regex: '/<ag_scene>\\s*([^｜|<]+?)\\s*[｜|]\\s*([^｜|<]+?)\\s*[｜|]\\s*([^<]+?)\\s*<\\/ag_scene>/gi',
        replace_string:
          '<div class="ag-scene-bar"><div class="ag-scene-crest">⚜</div><div class="ag-scene-main"><span class="ag-scene-loc">📍 $1</span><span class="ag-scene-meta"><span>⏰ $2</span><span>🌫️ $3</span></span></div></div>',
      }),
      makeRegex({
        id: 'content',
        find_regex: '/<content>\\s*([\\s\\S]*?)\\s*(?:<\\/content>|(?=<choices>|<UpdateVariable)|$)/gi',
        replace_string: '<div class="ag-prose-start"></div>\n\n$1\n\n<div class="ag-prose-end"></div>',
      }),
      makeRegex({
        id: 'choices',
        find_regex: '/<choices>\\s*([\\s\\S]*?)\\s*(?:<\\/choices>|(?=<UpdateVariable)|$)/gi',
        replace_string:
          '<div class="ag-choices"><details open><summary><span class="ag-ch-title">⚔️ 圣谕抉择</span></summary><div class="ag-opts">$1</div></details></div>',
      }),
      makeRegex({
        id: 'choice',
        find_regex: '/<choice>\\s*([\\s\\S]*?)\\s*<\\/choice>\\s*/gi',
        replace_string:
          '<div class="ag-opt"><span class="ag-opt-txt">$1</span><span class="ag-opt-edit" role="button" tabindex="0">✎</span></div>',
      }),
    ];

    const raw = [
      '<ag_scene>帝都·神陨大皇宫｜早会时分｜黄铜齿轮轰鸣</ag_scene>',
      '<content>',
      '高高撅向半空。*她伏低脖颈，泪痕满面地低语。* 「请裁决今日议案。」（暗中观察众人神色）',
      '',
      '恶意注入试探：<script>alert(1)</script><img src=x onerror=alert(2)>',
      '</content>',
      '<choices>',
      '<choice>批阅 **国库账册** 并传唤众臣</choice>',
      '<choice>巡视 <img src=x onerror=alert(3)> 边境军营</choice>',
      '</choices>',
    ].join('\n');

    const res = renderScopedScripts(raw, scripts, 'm1', 0, { placement: 2, charName: '测试', userName: '千夏' });
    if (!res) throw new Error('expected scoped render result');
    const html = res.html;

    // 1. 场景栏完整保留
    expect(html).toContain('class="ag-scene-bar"');
    expect(html).toContain('📍 帝都·神陨大皇宫');

    // 2. <content> 锚点转为 .ag-scroll-frame + .ag-seal-stamp，且正文 Markdown 斜体与「对话」/（独白）正确渲染
    expect(html).toContain('class="ag-scroll-frame"');
    expect(html).toContain('class="ag-seal-stamp"');
    expect(html).toContain('<em>她伏低脖颈，泪痕满面地低语。</em>');
    expect(html).not.toContain('*她伏低脖颈');
    expect(html).toContain('<span class="ag-dlg">「请裁决今日议案。」</span>');
    expect(html).toContain('<span class="ag-mind">（暗中观察众人神色）</span>');

    // 3. 嵌套 <choice> 正则成功渲染为 .ag-opt，无裸露 </choice> 标签，且保留 <details open>
    expect(html).toContain('class="ag-choices"');
    expect(html).toMatch(/<details\b[^>]*\bopen\b/);
    expect(html).toContain('class="ag-opt"');
    expect(html).toContain('<strong>国库账册</strong>');
    expect(html).not.toContain('</choice>');
    expect(html).not.toContain('&lt;/choice&gt;');

    // 4. F-P0-4 安全红线：LLM 捕获文本中的 script / img 全部 HTML 转义，不执行不注入
    expect(html).not.toContain('<script>');
    expect(html).not.toContain('<img ');
    expect(html).toContain('&lt;script&gt;alert(1)&lt;/script&gt;');
    expect(html).toContain('&lt;img src=x onerror=alert(2)&gt;');
    expect(res.blocks.every((b) => b.scripts.length === 0)).toBe(true);
  });

  it('replayMvuVariables 正确回放开场白 <UpdateVariable><JSONPatch> 对象补丁与 RFC6902 op:add 档案', () => {
    const greeting = [
      '开场正文',
      '<UpdateVariable><JSONPatch>[',
      '{"op":"replace","path":"/开局/界面风格","value":"熔炉赤卷"},',
      '{"op":"replace","path":"/NPC状态","value":{"伊格尼丝":{"在场状态":"在场","信仰值":420}}},',
      '{"op":"add","path":"/NPC状态/塞拉菲娜","value":{"在场状态":"在场","信仰值":460}},',
      '{"op":"replace","path":"/NPC状态/伊格尼丝/信仰值","value":450}',
      ']</JSONPatch></UpdateVariable>',
    ].join('\n');

    const vars = replayMvuVariables([{ role: 'assistant', content: greeting }]);
    const unwrapped = unwrapStatTree(vars.stat_data) as Record<string, Record<string, unknown>>;
    expect(unwrapped['开局']?.['界面风格']).toBe('熔炉赤卷');
    const npcs = unwrapped['NPC状态'] as Record<string, Record<string, unknown>>;
    expect(npcs['伊格尼丝']?.['信仰值']).toBe(450);
    expect(npcs['塞拉菲娜']?.['信仰值']).toBe(460);
    expect(Number.isNaN(npcs['塞拉菲娜'])).toBe(false);
  });

  it('dom-rpc upsertStyle 安全作用域化挂载宿主 <style>，attr/cleanupHostScriptAttrs 正确写入并切卡清理 #chat data-*', () => {
    const container = document.createElement('div');
    container.setAttribute('data-kd-scope', 'card-v10');
    const overlay = document.createElement('div');
    overlay.setAttribute('data-kd-overlay-root', '');
    overlay.setAttribute('data-kd-scope', 'card-v10');
    const chat = document.createElement('div');
    chat.id = 'chat';
    container.appendChild(overlay);
    container.appendChild(chat);
    document.body.appendChild(container);

    const targets = new Map<number, HTMLElement>();
    let seq = 0;
    const noop = () => {};

    applyJq(
      container,
      { kind: 'selector', value: 'head' },
      'upsertStyle',
      ['ag-divine-scroll-style', '#chat[data-ag-style="熔炉赤卷"] .ag-scene-bar { color: #ff6600; background: url(javascript:alert(1)); }'],
      null,
      'n',
      targets,
      () => ++seq,
      noop,
    );
    const styleEl = overlay.querySelector('style[data-kd-host-style-id="ag-divine-scroll-style"]');
    expect(styleEl).toBeTruthy();
    expect(styleEl?.textContent).toContain('[data-kd-scope="card-v10"] #chat[data-ag-style="熔炉赤卷"] .ag-scene-bar');
    expect(styleEl?.textContent).toContain('color: #ff6600');
    expect(styleEl?.textContent).not.toContain('javascript:');

    // 二次写入同 id 幂等覆盖而非堆积重复 <style>
    applyJq(
      container,
      { kind: 'selector', value: 'head' },
      'upsertStyle',
      ['ag-divine-scroll-style', '#chat .ag-scene-bar { color: #d4af37; }'],
      null,
      'n',
      targets,
      () => ++seq,
      noop,
    );
    expect(overlay.querySelectorAll('style[data-kd-host-style-id="ag-divine-scroll-style"]').length).toBe(1);
    expect(overlay.querySelector('style[data-kd-host-style-id="ag-divine-scroll-style"]')?.textContent).toContain('#d4af37');

    // #chat 主题属性写入与切卡清理
    applyJq(container, { kind: 'selector', value: '#chat' }, 'attr', ['data-ag-style', '熔炉赤卷'], null, 'n', targets, () => ++seq, noop);
    expect(chat.getAttribute('data-ag-style')).toBe('熔炉赤卷');
    cleanupHostScriptAttrs(container);
    expect(chat.getAttribute('data-ag-style')).toBeNull();

    container.remove();
  });

  it('runtime-compat 虚拟宿主文档拦截 <style> 不落沙箱 DOM（零 CSP 告警），且 #chat .ag-seal-stamp 正确派发 text RPC', () => {
    const ops: Array<Record<string, unknown>> = [];
    const src = getRuntimeCompatScript('null');
    const runner = new Function(
      'enqueue',
      'send',
      'warn',
      '__kdSavedLocal',
      'parent',
      `${src}\nreturn { hd: __kdVirtualHostDoc };`,
    );
    const { hd } = runner(
      (op: Record<string, unknown>) => ops.push(op),
      () => {},
      () => {},
      {},
      window,
    ) as { hd: Document };

    expect(hd).toBeTruthy();
    const styleEl = hd.createElement('style');
    styleEl.id = 'ag-v1-theme-css';
    hd.head.appendChild(styleEl);
    // 不插入真实 hd.head DOM，避免触发 /sandbox.html style-src 'none' CSP 告警
    expect(hd.head.querySelectorAll('style').length).toBe(0);
    expect(hd.getElementById('ag-v1-theme-css')).toBe(styleEl);

    styleEl.textContent = '#chat[data-ag-style] { color: gold; }';
    expect(ops.some((o) => o.method === 'upsertStyle' && Array.isArray(o.args) && o.args[0] === 'ag-v1-theme-css')).toBe(true);

    const chatEl = hd.getElementById('chat');
    if (!chatEl) throw new Error('expected #chat element');
    const stamps = chatEl.querySelectorAll('.ag-seal-stamp');
    expect(stamps.length).toBe(1);
    stamps[0].textContent = '皇廷圣谕';
    expect(
      ops.some(
        (o) =>
          o.method === 'text' &&
          (o.ref as { value?: string } | undefined)?.value === '#chat .ag-seal-stamp' &&
          Array.isArray(o.args) &&
          o.args[0] === '皇廷圣谕',
      ),
    ).toBe(true);

    styleEl.remove();
    expect(hd.getElementById('ag-v1-theme-css')).toBeNull();
  });
});
