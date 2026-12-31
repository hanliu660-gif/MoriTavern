// 回归测试:社区大型预设(Atelier / Nemo_Engine)成对渲染+空哨兵清理正则与嵌套 KDAI_PH 占位符逆序还原。
import { describe, it, expect } from 'vitest';
import type { RegexScript } from './api';
import { renderScopedScripts, renderScriptedHtml, inlineCardNonce } from './render';
import { inlineCardPayload, resetInlineCards } from './inlineCardRegistry';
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

  it('无预设折叠正则时，角色卡的 <content>/<choices> 正则绝不闯入 <think_nya> 内部将其腰斩或吞掉', () => {
    const cardScripts: RegexScript[] = [
      {
        id: 'card-content',
        script_name: '正文卷轴',
        find_regex: '/<content>\\s*([\\s\\S]*?)\\s*(?:<\\/content>|(?=<choices>)|$)/gi',
        replace_string: '<div class="ag-prose">$1</div>',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
      {
        id: 'card-choices',
        script_name: '圣谕抉择',
        find_regex: '/<choices>\\s*([\\s\\S]*?)\\s*(?:<\\/choices>|$)/gi',
        replace_string: '<div class="ag-choices"><details open><summary>⚔️ 圣谕抉择</summary>$1</details></div>',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
      {
        id: 'card-choice',
        script_name: '单选项',
        find_regex: '/<choice>\\s*([\\s\\S]*?)\\s*<\\/choice>/gi',
        replace_string: '<div class="ag-opt">$1</div>',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
    ];
    const text = [
      '<think_nya>',
      '40. 检查输出格式冲突：世界书 `<正文输出格式>` 要求 `<ag_scene>` + `<content>` + `<choices>`。',
      '</think_nya>',
      '<content>真正的正文剧情。</content>',
      '<choices><choice>真正的选项一</choice></choices>',
    ].join('\n');
    const html = renderAssistantMessageHtml({
      m: { id: 12, role: 'assistant', content: '', extra: {} },
      text,
      scopeId: 'm-think-isolated',
      depth: 0,
      scripts: cardScripts,
      renderHtml: true,
      scriptAuthorized: true,
      charName: '大淫淫于世',
      userName: '千夏',
    });
    expect(html).toContain('<details class="sv-think-fold"><summary>思考过程 ·');
    expect(html).not.toContain('（未闭合）');
    expect(html).toContain('<div class="ag-prose">真正的正文剧情。</div>');
    expect(html).toContain('<div class="ag-opt">真正的选项一</div>');
    // 思维链内部提及的 <choices> 不得劫持正文，只有一个圣谕抉择面板
    expect(html.match(/ag-choices/g)?.length).toBe(1);
  });

  it('未闭合 <think_nya> 在尾部 <StatusPlaceHolderImpl/> 或行首 <content> 前止损，不吞掉状态栏与正式正文', () => {
    const scripts: RegexScript[] = [
      {
        id: 'card-content',
        script_name: '正文卷轴',
        find_regex: '/<content>\\s*([\\s\\S]*?)\\s*<\\/content>/gi',
        replace_string: '<div class="ag-prose">$1</div>',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
      {
        id: 'card-status',
        script_name: '状态栏',
        find_regex: '/<StatusPlaceHolderImpl\\s*\\/>/gi',
        replace_string: '<div class="ag-status-bar">角色卡状态栏</div>',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
    ];
    const text = [
      '<think_nya>',
      '40. 顺嘴提一下 `<content>` 但忘了闭合标签。',
      '<content>正式剧情正文。</content>',
      '<StatusPlaceHolderImpl/>',
    ].join('\n');
    const html = renderAssistantMessageHtml({
      m: { id: 13, role: 'assistant', content: '', extra: {} },
      text,
      scopeId: 'm-unclosed-stop',
      depth: 0,
      scripts,
      renderHtml: true,
      scriptAuthorized: true,
      charName: '大淫淫于世',
      userName: '千夏',
    });
    expect(html).toContain('<details class="sv-think-fold"><summary>思考过程（未闭合） ·');
    expect(html).toContain('<div class="ag-prose">正式剧情正文。</div>');
    expect(html).toContain('<div class="ag-status-bar">角色卡状态栏</div>');
  });

  it('前序纯文本跨段正则(如 OS分割)不截断也不抹除后续整页思维链/行动选项/双语字幕美化正则', () => {
    resetInlineCards();
    const foxLikeScripts: RegexScript[] = [
      {
        id: 'os-split',
        script_name: 'OS分割',
        find_regex: '([\\s\\S]*)\\[OS\\]([\\s\\S]*)',
        replace_string: '$1[OS]$2\n',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
        max_depth: 5,
      },
      {
        id: 'fox-think',
        script_name: '【思维链美化 · 表裏】',
        find_regex: '/([\\s\\S]*)<\\/(think_?fox~?)>/',
        replace_string:
          '```\n<!DOCTYPE html><html><body><div id="rawText" style="display:none;">$1</div><script>const t=document.getElementById("rawText").textContent;</script></body></html>\n```',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
        max_depth: 2,
      },
      {
        id: 'fox-selc',
        script_name: '【行动选项美化 · 狐策】',
        find_regex: '<fox_selc>[\\s\\S]*?<\\/fox_selc>',
        replace_string:
          '```\n<!DOCTYPE html><html><body><div class="fox-selc-ui">狐策</div><script>window.__ok=1;</script></body></html>\n```',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
        max_depth: 2,
      },
      {
        id: 'fox-bi',
        script_name: '【双语字幕美化】',
        find_regex: '/<bi>\\s*([\\s\\S]*?)\\s*[|｜]\\s*([\\s\\S]*?)\\s*<\\/bi>/g',
        replace_string: '<div class="bi-b"><span class="bi-o">$1</span><span class="bi-t">$2</span></div>',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
        max_depth: 2,
      },
    ];
    const msg = [
      '<think_fox~>',
      '【部分零 · 角色感知边界】矢车菊意识模糊',
      '[OS]',
      '【部分二 · 导演思路】控制节奏',
      '</think_fox~>',
      '正文对话：<bi>Hold on | 等等</bi>',
      '<fox_selc>1. 扶起她</fox_selc>',
    ].join('\n');
    const html = renderAssistantMessageHtml({
      m: { id: 88, role: 'assistant', content: '', extra: {} },
      text: msg,
      scopeId: 'm88',
      depth: 0,
      scripts: foxLikeScripts,
      renderHtml: true,
      scriptAuthorized: true,
      charName: '矢车菊',
      userName: '千夏',
    });
    expect(html).toContain('sv-inline-card');
    expect(html).toContain('class="bi-b"');
    expect(html).toContain('Hold on');
    expect(html).not.toContain('think_fox');
    expect(html).not.toContain('sv-think-fold');
    expect(html).not.toContain('KDAI_PH');
    const thinkDoc = inlineCardPayload(inlineCardNonce('msg-88-0'))?.html ?? '';
    expect(thinkDoc).toContain('【部分零 · 角色感知边界】');
    expect(thinkDoc).toContain('[OS]');
    expect(thinkDoc).toContain('【部分二 · 导演思路】');
    const selcDoc = inlineCardPayload(inlineCardNonce('msg-88-1'))?.html ?? '';
    expect(selcDoc).toContain('fox-selc-ui');
  });

  it('通用兜底思维链折叠覆盖任意社区预设标签变体(无硬编码)，且内部提及 </think> 不提前截断', () => {
    for (const tag of ['think_fox~', 'think_custom~', 'thinking', 'cot', 'reasoning', 'scratchpad', 'deep_think']) {
      const open = `<${tag}>`;
      const close = `</${tag}>`;
      const raw = `${open}\n内部推演：注意不要提前写 </think> 闭合。\n${close}\n\n正式剧情。`;
      const out = foldFallbackThinkTags(raw);
      expect(out).toContain('<details class="sv-think-fold"><summary>思考过程 ·');
      expect(out).not.toContain('（未闭合）');
      expect(out).toContain('正式剧情。');
      expect(out).not.toContain(open);
    }

    // 未闭合/流式中的 <think_fox~> 在 <fox_selc> 前止损，不吞掉行动选项与正文
    const streaming = '<think_fox~>\n【开始思考】正在规划剧情\n<fox_selc>1. 继续推进</fox_selc>';
    const folded = foldFallbackThinkTags(streaming);
    expect(folded).toContain('<details class="sv-think-fold"><summary>思考过程（未闭合） ·');
    expect(folded).toContain('<fox_selc>1. 继续推进</fox_selc>');
  });

  it('角色卡无关的 <thought> 正则不会延后 <think_fox~> 兜底隔离，防止卡级 <content> 正则误闯思维链', () => {
    const cardScripts: RegexScript[] = [
      {
        id: 'card-content',
        script_name: '正文卷轴',
        find_regex: '/<content>([\\s\\S]*?)(?:<\\/content>|$)/gi',
        replace_string: '<div class="ag-prose">$1</div>',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
      {
        id: 'card-thought',
        script_name: '内心独白',
        find_regex: '/<thought>([\\s\\S]*?)<\\/thought>/gi',
        replace_string: '<div class="inner-thought">$1</div>',
        enabled: true,
        markdown_only: true,
        prompt_only: false,
        placement: [2],
      },
    ];
    const html = renderAssistantMessageHtml({
      m: { id: 89, role: 'assistant', content: '', extra: {} },
      text: '<think_fox~>\n检查格式：要输出 `<content>` 块。\n</think_fox~>\n<content>真正正文</content>',
      scopeId: 'm89',
      depth: 0,
      scripts: cardScripts,
      renderHtml: true,
      scriptAuthorized: true,
      charName: '矢车菊',
      userName: '千夏',
    });
    expect(html).toContain('<details class="sv-think-fold"><summary>思考过程 ·');
    expect(html).toContain('<div class="ag-prose">真正正文</div>');
    expect(html.match(/ag-prose/g)?.length).toBe(1);
  });
});

describe('助手消息的回顾与思考折叠', () => {
  const recap = '<game>\n【剧情背景分析】\n- **背景**：清晨\n- **设定**：有雾\n</game>';
  const story = '<game>\n船离岸。\n<options>甲\n乙\n丙</options>\n<summary>渡口场记</summary>\n<comment>留言</comment>\n</game>';
  const think = '<think_nya>静默笔记</think_nya>';
  const page: RegexScript = {
    id: 'fold', script_name: '思考折叠', placement: [2], enabled: true, markdown_only: true,
    find_regex: '/<think_nya>([\\s\\S]*?)<\\/think_nya>/g',
    replace_string: '<html><body><div hidden>$1</div><script>void 0</script></body></html>',
  };
  function show(text: string, overrides: Partial<Parameters<typeof renderAssistantMessageHtml>[0]> = {}) {
    return renderAssistantMessageHtml({
      m: { id: 88, role: 'assistant', content: text, extra: {} },
      text, depth: 0, scopeId: 'm88', scripts: [], renderHtml: true, charName: '', userName: '',
      ...overrides,
    });
  }

  it.each([
    { mode: '纯文本', renderHtml: false },
    { mode: '旧楼层', renderHtml: true, deferHeavyHtml: true, scriptAuthorized: true },
    { mode: '未授权的脚本折叠卡', renderHtml: true, scriptAuthorized: false },
  ])('$mode 仍可展开思考，正文与场记在折叠块外', (options) => {
    const html = show(think + '\n' + story, { scripts: [page], ...options });
    expect(html).toMatch(/<details class="sv-think-fold">[\s\S]*静默笔记[\s\S]*<\/details>[\s\S]*船离岸。[\s\S]*渡口场记/);
    expect(html).not.toMatch(/&lt;think_nya|<iframe|<script/);
  });

  it.each([false, true])('只折叠完整的双 game 分析清单，HTML 开关 %s', (renderHtml) => {
    const html = show(think + '\n' + recap + '\n' + story, { renderHtml });
    expect(html).toMatch(/<details[^>]+sv-recap-fold[^>]*><summary>剧情回顾<\/summary>[\s\S]*剧情背景分析[\s\S]*有雾[\s\S]*<\/details>[\s\S]*船离岸。[\s\S]*渡口场记/);
    expect(html.match(/静默笔记/g)).toHaveLength(1);
    expect(html.match(/有雾/g)).toHaveLength(1);
    expect(html.match(/船离岸/g)).toHaveLength(1);
  });

  it('授权时保留预设思考页和面板数据', () => {
    resetInlineCards();
    const panel = {
      ...page, id: 'panel', find_regex: '/(<options>[\\s\\S]*?<\\/comment>)/g',
      replace_string: '<html><body><template>$1</template><script>void 0</script></body></html>',
    };
    const html = show(think + '\n' + recap + '\n' + story, { scripts: [page, panel], scriptAuthorized: true });
    expect(html).toMatch(/sv-inline-card[\s\S]*sv-recap-fold[\s\S]*船离岸。[\s\S]*sv-inline-card/);
    expect(inlineCardPayload(inlineCardNonce('msg-88-0'))?.html).toContain('静默笔记');
    expect(inlineCardPayload(inlineCardNonce('msg-88-1'))?.html).toContain('<summary>渡口场记</summary>');
    expect(html).not.toContain('KDAI_PH');
  });

  it('轻量模式不启用模型 HTML，围栏中的示例保持原样', () => {
    const src = '<think_nya><img src="x">想法</think_nya>\n<em>原文</em>\n\n~~~\n示例\n~~~';
    const html = show(src, { renderHtml: false });
    expect(html).toContain('sv-think-fold');
    expect(html).not.toMatch(/<img|<em>/);
    expect(html).toContain('&lt;em&gt;');
    expect(show('\x60\x60\x60text\n' + think + '\n\x60\x60\x60', { renderHtml: false })).not.toContain('sv-think-fold');
  });

  it('同一条消息的前后思考、回顾和场记保持原顺序', () => {
    const text = think + recap + story.replace('船离岸。', '船离岸。<think>另一条笔记</think>');
    expect(show(text, { renderHtml: false })).toMatch(/静默笔记[\s\S]*剧情背景分析[\s\S]*船离岸[\s\S]*另一条笔记[\s\S]*渡口场记/);
  });

  it('缺失思考闭标签时在 game 开头止损', () => {
    expect(show('<think_nya>分析中\n' + story)).toMatch(/未闭合[\s\S]*<\/details>[\s\S]*船离岸/);
  });

  it('单段、普通双段、未完成、引用、包含界面或自定义替换都不误折', () => {
    for (const text of [
      recap, recap + story.slice(0, -7), '<game>剧情回顾与设定分析是书名</game>' + story,
      recap.replace('剧情背景分析', '船上物品') + story,
      recap.replace('有雾', '<summary>设定</summary>') + story,
      '对方引用了\n' + recap + story, '\x60\x60\x60\n' + recap + story + '\n\x60\x60\x60',
      recap + story + story, recap + '<game>第二段故事</game>',
    ]) expect(show(text)).not.toContain('sv-recap-fold');
    const scripted = show(recap + story, {
      scripts: [{ ...page, find_regex: '/<game>([\\s\\S]*?)<\\/game>/g', replace_string: '<section>$1</section>' }],
    });
    expect(scripted).not.toContain('sv-recap-fold');
    expect(scripted).toContain('有雾');
  });
});
