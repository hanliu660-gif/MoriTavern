import { describe, expect, it } from 'vitest';
import { blankProject } from './files';
import { buildPrompt, diffLines, reviewProposal } from './proposal';

describe('AI 提议先审核后写入', () => {
  const files = [...blankProject().files.filter(f => f.path !== 'README.md'),
    { path: 'README.md', text: '不发送这个' }];
  const selected = ['manifest.json', 'main.js'];
  const proposed = { summary: '更新面板', changes: [{ path: 'main.js', text: 'mori.ui.toast("更新");' }] };

  it('只把选择的项目文本和有限历史交给宿主，二进制与未选择内容始终排除', () => {
    const bytes = { path: 'assets/a.png', base64: 'AA==' };
    const request = buildPrompt('  制作面板  ', [...files, bytes], [...selected, bytes.path], []);
    expect(request.instruction).toBe('制作面板');
    expect(request.files.map(f => f.path)).toEqual(selected);
    expect(request.history).toEqual([]);
    expect(JSON.stringify(request)).not.toContain('不发送');
    expect(() => buildPrompt('   ', files, selected, [])).toThrow();
    expect(() => buildPrompt('整理', [{ path: 'main.js', text: '字'.repeat(33000) }], ['main.js'], [])).toThrow(/96/);
  });

  it('不修改原始文件，新增文本和替换可复核，提案对象不得再改变已复核结果', () => {
    const input = JSON.stringify(files);
    const raw = { summary: '改动', changes: [{ ...proposed.changes[0] }, { path: 'ui/view.json', text: '{}' }] };
    const review = reviewProposal(files, selected, raw);
    expect(JSON.stringify(files)).toBe(input);
    raw.changes[0].text = '改变后的内容';
    expect(review.files.find(f => f.path === 'main.js')?.text).toBe(proposed.changes[0].text);
    expect(review.edits.map(e => e.path)).toEqual(['main.js', 'ui/view.json']);
    expect(review.edits[1].kind).toBe('added');
    expect(review.edits[0].kind).toBe('changed');
  });

  it('拒绝越权删除、隐藏文件覆写、二进制、未知字段、过量、重复或空更新', () => {
    const edits = [
      [{ path: 'main.js', remove: true }], [{ path: 'README.md', text: '改写' }],
      [{ path: 'assets/p.png', text: '内容' }], [{ path: '/main.js', text: 'a' }],
      [{ path: 'main.js', text: 'a', remove: true }], [{ path: 'main.js', text: 'a', run: true }],
      [{ path: 'ui/b.json', text: 'oops' }], [{ path: 'main.js', base64: 'AA==' }],
      [{ path: 'main.js', text: '字'.repeat(33000) }],
      [proposed.changes[0], proposed.changes[0]], [],
      Array.from({ length: 9 }, (_, i) => ({ path: 'ui/' + i + '.json', text: '{}' })),
    ];
    for (const changes of edits) expect(() => reviewProposal(files, selected, { summary: '测试', changes })).toThrow();
    expect(() => reviewProposal(files, selected, { ...proposed, run: true })).toThrow();
    const same = files.find(f => f.path === 'main.js')?.text;
    expect(() => reviewProposal(files, selected, { ...proposed, changes: [{ path: 'main.js', text: same }] })).toThrow();
  });

  it('能完整说明删除和换行差异，过长差异保留原文供逐份核对', () => {
    const review = reviewProposal(files, [...selected, 'README.md'], {
      summary: '去掉说明', changes: [{ path: 'README.md', remove: true }],
    });
    expect(review.edits[0].kind).toBe('removed');
    expect(review.edits[0].before).toContain('不发送');
    expect(diffLines('a\nb\nz', 'a\nc\nz')?.map(l => l.kind)).toEqual(['same', 'removed', 'added', 'same']);
    expect(diffLines('a\n', 'a')?.some(l => l.kind === 'removed')).toBe(true);
    expect(diffLines('a\n'.repeat(600), 'b\n'.repeat(600))).toBeNull();
  });
});
