import { expect, it } from 'vitest';
import volume from './Volume.vue?raw';
import pages from './Pages.vue?raw';
import section from './ReaderSection.vue?raw';
import params from './ReaderParams.vue?raw';
import scripts from './ReaderScripts.vue?raw';
import inspector from '../PromptInspectorModal.vue?raw';
import input from '../chat/useChatInputController.ts?raw';
import chat from '../../stores/chat.ts?raw';
import windowSource from '../ChatWindow.vue?raw';
import character from '../character-hub/CharacterHubModal.vue?raw';
import group from '../GroupChatModal.vue?raw';

it('回复与会话设置不再读取任务配置，保留思考强度与当前角色预设', () => {
  expect(params).toContain('store.setReasoningEffort');
  expect(params).toContain('store.setAgentMode');
  expect(inspector).toContain('api.previewPresetMessages');
  expect(section).toContain('store.requestSettingsClose');
  expect([params, input, inspector, section].join('\n')).not.toMatch(
    /AUTH_MODES|setAuthorizationMode|authorizationMode|appMode|TASK_ONLY|ROLEPLAY_ONLY|settingsMode|editingMode|previewSettingsMode/,
  );
});

it('聊天事件只归属当前会话，旧任务事件桥已移除', () => {
  expect(chat).toContain('session_id: currentSessionId.value');
  expect(chat).not.toMatch(/registerChatEventSink|event.type === 'task'/);
});

it('互动入口只换消息画布，保留一套输入与导航、脚本和卡片显示', () => {
  expect([volume, pages, scripts].join('\n')).not.toMatch(/workbench|完整工作台/);
  expect(volume).toContain('<ChatWindow');
  expect(volume).toContain('useChatInputController(');
  expect(windowSource).not.toMatch(/<ChatInput|<ChatTopbar|<ChatEmptyStage/);
  expect(windowSource).toContain('<ChatMessageItem');
  expect(windowSource).toContain('<RenderPanelHost');
  expect(windowSource).toContain('<ScriptPanelModal');
  expect(volume).toContain('<CardScriptButtonsBar');
  expect(windowSource).not.toContain('<CardScriptButtonsBar');
});

it('群聊及角色档案不依赖旧侧栏，提取入口继续共用', () => {
  for (const source of [character, group]) {
    expect(source).toContain('/CharacterExtractModal.vue');
    expect(source).not.toContain('/sidebar/');
  }
});
