import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import app from '../../App.vue?raw';
import volume from './Volume.vue?raw';
import quickManager from '../QuickBarManagerModal.vue?raw';

it('正式入口固定为阅读器，同一会话按内容渲染 HTML，无需额外切换视图', () => {
  const index = readFileSync(new URL('../../../index.html', import.meta.url), 'utf8');
  expect(index).toContain('<meta name="mori-reader" content="volume"');
  expect(index).not.toContain('name="mori-edition"');
  expect(app).toContain('<Volume :restoring="restoringChat"');
  expect(app).not.toMatch(/fullWorkbench|appMode|<ChatWindow|<TaskBoard/);
  expect(volume).toContain('<ChatWindow');
  expect(volume).not.toMatch(/互动视图|返回阅读|toggleInteractive/);
  expect(volume).toContain('chat.renderHtml');
  expect(volume).toContain('mori-volume');
  // 安卓首屏必须等外层解除 inert 后才创建阅读框架，避免首轮触控被吞。
  expect(volume).toContain('v-if="!isAndroidTauri || store.splashDone" class="mori-volume"');
  const header = volume.slice(volume.indexOf('<header>'), volume.indexOf('</header>'));
  expect(header).not.toContain('aria-label="返回"');
  expect(header).toContain('aria-label="角色库和会话"');
  expect(volume).not.toContain('navBack');
});

import hub from '../character-hub/useHubSessions.ts?raw';
import library from './Library.vue?raw';
import extras from './MessageExtras.vue?raw';
import pins from './ReaderPins.vue?raw';
import replies from '../QuickRepliesModal.vue?raw';
import scripts from './ReaderScripts.vue?raw';
import summary from './ReaderSummary.vue?raw';
import pages from './Pages.vue?raw';
import bindings from './Bindings.vue?raw';
import cover from '../scene/SceneCover.vue?raw';
import deletion from '../../composables/useSessionDeletion.ts?raw';
import progress from '../../composables/useCompactionJob.ts?raw';

it('角色列表保留分批加载及折叠入口，跨角色切换时复位导入目标', () => {
  expect(library).toContain('<ShelfList');
  expect(library).toContain('收起侧栏');
  expect(hub).toMatch(/watch\(\(\) => character.value\?\.id,[^\n]*all.value = false;[^\n]*target = undefined/);
  expect(deletion).toContain('if (deleting.value) return');
  expect(deletion.indexOf('await askConfirm')).toBeGreaterThan(0);
  expect(deletion.indexOf('await store.deleteSession')).toBeGreaterThan(deletion.indexOf('await askConfirm'));
});

it('保留阅读页常用操作、回复预览、脚本管理和摘要入口', () => {
  expect(extras).toContain('上一个版本');
  expect(pins).toContain('上移');
  expect(replies).toContain('!quickAutoSend');
  expect(replies).toContain('data-use');
  expect(volume).toContain('input.fillQuickReply(saved)');
  expect(scripts).toContain("emit('open','scripts')");
  expect(summary).toContain("$emit('memory')");
  expect(progress).toContain('controller.abort()');
  expect(progress).toContain('session() === id');
});

it('插画版可选主题、查看独立角色绑定并重新打开全部会话', () => {
  expect(pages).toContain('book.chooseSkin(s[0])');
  expect(pages).toContain('store.setChatLayoutStyle');
  expect(pages).not.toContain('quickBar.setDisplayMode');
  expect(quickManager).toContain("qb.setDisplayMode('always')");
  expect(quickManager).toContain("qb.setDisplayMode('collapsible')");
  expect(volume).toContain('openQuickBarManager()');
  expect(pages).toContain('setMotionMode');
  expect(volume).toContain("open('sessions')");
  expect(pages).toContain('matchingSessions.slice(0, limit)');
  expect(bindings).toContain('角色面具');
  expect(bindings).toContain('角色预设');
  expect(cover).toContain('props.sessionId');
  expect(cover).toContain('edition?.places');
});

it('阅读页的主题覆盖系统栏，安全区交给书页内部处理', () => {
  const css = readFileSync(new URL('./reader.css', import.meta.url), 'utf8');
  expect(app).toMatch(/class="[^"]*sv-frame-col[^"]*reader-mode[^"]*"/);
  expect(app).not.toMatch(/\.sv-frame-col\.reader-mode\s*\{[^}]*padding-top:/);
  expect(volume).toContain('observeSafeArea(');
  expect(css).toContain('var(--safe-top)');
  expect(css).toContain('var(--safe-bottom)');
});
