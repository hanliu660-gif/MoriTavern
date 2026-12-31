import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import library from './reader/Library.vue?raw';
import pages from './reader/Pages.vue?raw';
import face from './reader/Face.vue?raw';

const css = readFileSync(new URL('./reader/original/style.css', import.meta.url), 'utf8');

describe('阅读器角色列表的桌面与手机入口', () => {
  it('按总数分批展示，搜索与角色库保留独立入口', () => {
    expect(library).toContain('角色库 <small>{{ characters.length }}</small>');
    expect(library).toContain('characters.slice(0, limit)');
    expect(library).toContain('aria-label="浏览角色"');
    expect(pages).toContain('matchingCharacters.slice(0, roleLimit)');
    expect(pages).toContain('aria-label="按角色标签筛选"');
    expect(library).toContain('aria-label="搜索角色、标签、会话和功能"');
  });

  it('角色头像可回退到姓名首字，长名称与描述省略', () => {
    expect(library).toContain('<Face :url="portrait(c.avatar_path)"');
    expect(face).toContain('name.charAt(0)');
    expect(css).toContain('.person .names b{font-size:15px}');
    expect(css).toContain('.names b,.names small,.cut{white-space:nowrap;overflow:hidden;text-overflow:ellipsis}');
  });

  it('当前角色高亮使用主题色，列表和搜索结果按同一角色 ID 判定', () => {
    expect(library).toContain('selected: c.id === store.currentCharacterId');
    expect(pages).toContain('selected:c.id===store.currentCharacterId');
    expect(css).toContain('.selected,.selected>.icon{color:var(--accent);background:var(--soft)}');
  });

  it('手机角色与会话列表支持窄屏和独立滚动', () => {
    expect(css).toContain('@container stage (max-width:690px)');
    expect(css).toContain('.sideScroll{overflow:auto;flex:1');
    expect(css).toContain('.names{min-width:0;display:block;text-align:left;flex:1}');
  });
});
