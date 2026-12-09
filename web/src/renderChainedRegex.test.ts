// 回归测试:社区大型预设(Atelier / Nemo_Engine)成对渲染+空哨兵清理正则与嵌套 KDAI_PH 占位符逆序还原。
import { describe, it, expect } from 'vitest';
import type { RegexScript } from './api';
import { renderScopedScripts, renderScriptedHtml } from './render';
import { foldFallbackThinkTags } from './utils/htmlCompat';
import { renderAssistantMessageHtml } from './composables/useMessageItemRender';

describe('renderScopedScripts:成对空哨兵清理与嵌套占位符逆序还原', () => {
  it('Atelier/Nemo 成对渲染+空哨兵清理在无真实命中时归零为 null,绝不泄露 KDAI_PH', () => {
    const scripts: RegexScript[] = [
      {
        id: 'dice-1',
        script_name: 'Atelier Dice 01',
        find_regex: '/(?<ndPrefix>[\\s\\S]*?)(?:<nemo-roll>(?<ndOutcome>[^<]+)<\\/nemo-roll>|(?![\\s\\S]))/g',
        replace_string:
          '$<ndPrefix><!--DICE_BEGIN--><section class="nemo-dice" data-outcome="$<ndOutcome>"></section><!--DICE_END-->',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
      {
        id: 'dice-2',
        script_name: 'Atelier Dice 02 cleanup',
        find_regex: '/<!--DICE_BEGIN--><section class="nemo-dice" data-outcome=""><\\/section><!--DICE_END-->/g',
        replace_string: '',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
      {
        id: 'thought-1',
        script_name: 'Nemo Thought 01',
        find_regex: '/(?<nitPrefix>[\\s\\S]*?)(?:`(?<nitText>[^`]+)`|(?![\\s\\S]))/g',
        replace_string: '$<nitPrefix><span class="nemo-internal-thought"><em>$<nitText></em></span>',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
      {
        id: 'thought-2',
        script_name: 'Nemo Thought cleanup',
        find_regex: '/<span class="nemo-internal-thought"><em><\\/em><\\/span>/g',
        replace_string: '',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
    ];

    const text = '<details><summary>角色面板</summary><div>生命值 100</div></details>\n正文内容';
    const res = renderScopedScripts(text, scripts, 'm-cn', 0, { placement: 2 });
    // 全部空哨兵被清理回滚,正文未改动 → 返回 null 交由外层 HTML 子集渲染 <details>
    expect(res).toBeNull();
  });

  it('后层 HTML 脚本捕获前层 KDAI_PH 占位符时按逆序还原且保持 XSS 转义', () => {
    const scripts: RegexScript[] = [
      {
        id: 's1',
        script_name: 'inner highlight',
        find_regex: '/\\[HP:(\\d+)\\]/g',
        replace_string: '<span class="hp-badge">$1</span>',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
      {
        id: 's2',
        script_name: 'outer wrap',
        find_regex: '/^([\\s\\S]+)$/g',
        replace_string: '<div class="outer-box">$1</div>',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
    ];

    const scoped = renderScopedScripts('状态 [HP:95] <img src=x onerror=alert(1)>', scripts, 'nest-1', 0, {
      placement: 2,
    });
    expect(scoped).not.toBeNull();
    if (!scoped) throw new Error('expected scoped result');
    expect(scoped.html).not.toContain('KDAI_PH_');
    expect(scoped.html).toContain('hp-badge');
    expect(scoped.html).toContain('95');
    expect(scoped.html).toContain('&lt;img');
    expect(scoped.html).not.toContain('<img');

    const flat = renderScriptedHtml('状态 [HP:95] <script>alert(1)</script>', scripts, 0, { placement: 2 });
    expect(flat).not.toContain('KDAI_PH_');
    expect(flat).toContain('hp-badge');
    expect(flat).not.toContain('<script>');
  });
});

describe('foldFallbackThinkTags: 思维链兜底折叠与预设正则优先', () => {
  it('命中预设正则时完全由预设接管，不注入兜底 details', () => {
    const presetScripts: RegexScript[] = [
      {
        id: 'meow-fold',
        script_name: '思维链折叠 2.5',
        find_regex: '/<(?:think_nya|report_nya)~?>([\\s\\S]*?)<\\/(?:think_nya|report_nya)~?>/g',
        replace_string: '<div class="preset-fold-box">$1</div>',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
    ];
    const html = renderAssistantMessageHtml({
      m: { id: 10, role: 'assistant', content: '', extra: {} },
      text: '<think_nya>喵呜思考中</think_nya>\n正文剧情',
      scopeId: 'm-preset-win',
      depth: 0,
      scripts: presetScripts,
      renderHtml: true,
      scriptAuthorized: true,
      charName: '小猫',
      userName: '主人',
    });
    expect(html).toContain('preset-fold-box');
    expect(html).not.toContain('sv-think-fold');
    expect(html).toContain('正文剧情');
  });

  it('无预设正则或标签变体未命中时自动折入 sv-think-fold，保留正文与围栏内示例', () => {
    const html = renderAssistantMessageHtml({
      m: { id: 11, role: 'assistant', content: '', extra: {} },
      text: '<think_nya>\n0. 强制历史设定回顾\n```yaml\na: 1\n```\n</think_nya>\n\n真正剧情开始。',
      scopeId: 'm-fallback-closed',
      depth: 0,
      scripts: [],
      renderHtml: true,
      scriptAuthorized: false,
      charName: '小猫',
      userName: '主人',
    });
    expect(html).toContain('<details class="sv-think-fold">');
    expect(html).toContain('<summary>思考过程 ·');
    expect(html).toContain('真正剧情开始。');
    expect(html).not.toContain('&lt;think_nya&gt;');

    // 代码围栏中的示例标签保持原样
    const fenced = '```html\n<think_nya>example</think_nya>\n```';
    expect(foldFallbackThinkTags(fenced)).toBe(fenced);
  });

  it('未闭合截断的 <think_nya> 也折入未闭合提示块，且屏蔽内部恶意 </details>', () => {
    const out = foldFallbackThinkTags('<think_nya>\n思考到一半</details>还没完');
    expect(out).toContain('<details class="sv-think-fold"><summary>思考过程（未闭合） ·');
    expect(out).toContain('&lt;/details&gt;还没完');
  });
});
