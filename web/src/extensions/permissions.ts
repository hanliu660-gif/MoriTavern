import type {
  Capability, EventName, PanelSpec, PluginAction, PluginManifest, PluginView, RunResult,
} from './contract';

export const capabilityLabels: Record<Capability, string> = {
  ui: '显示面板、快捷按钮、提示与对话框',
  theme: '更改酒馆外观和阅读样式',
  'chat.read': '读取当前会话标题和最近 100 条已加载消息',
  'chat.draft': '提议替换当前草稿',
  'chat.write': '提议修改已加载的消息',
  'character.read': '读取当前角色名、简介和开场白',
  'character.write': '提议修改角色名、简介或开场白',
  'worldbook.read': '读取当前角色关联的世界书条目',
  'worldbook.write': '提议修改世界书条目正文',
  'memory.read': '读取当前剧情的记忆',
  'memory.write': '提议添加或修改记忆',
  'variables.read': '读取当前会话的剧情变量',
  'variables.write': '提议设置当前会话的剧情变量',
  model: '请求使用当前模型，可能产生费用',
  events: '订阅消息、角色、会话和主题变化',
  storage: '保存本插件独立数据',
  settings: '读取本插件的设置表单',
  media: '读取你为该插件选择的图片或音频',
  debug: '在本机显示插件日志和运行耗时',
};

const operation: Record<PluginAction['type'], Capability> = {
  'ui.dialog': 'ui', 'ui.toast': 'ui', 'chat.draft': 'chat.draft', 'chat.edit': 'chat.write',
  'character.update': 'character.write', 'worldbook.update': 'worldbook.write', 'memory.add': 'memory.write',
  'memory.update': 'memory.write', 'variables.set': 'variables.write', 'model.generate': 'model',
  'media.pick': 'media', 'plugin.uninstall': 'ui',
};

export function approvalText(next: PluginManifest, current?: PluginManifest | null): string {
  const changes = current ? next.permissions.filter(p => !current.permissions.includes(p)) : [];
  const list = next.permissions.map(p => (changes.includes(p) ? '新增 · ' : '· ') + capabilityLabels[p]);
  const changedAuthor = current && current.author !== next.author;
  return [
    next.name + '（' + next.id + '）',
    '版本 ' + (current ? current.version + ' → ' : '') + next.version,
    changedAuthor ? '作者已变更，请核实来源\n' + current.author + ' → ' + next.author : '作者自述为 ' + next.author,
    '启用后可以',
    ...list.length ? list : ['· 仅使用插件基础生命周期'],
    '修改资料、使用模型或选取媒体时，酒馆会再次询问你。',
  ].join('\n');
}

export function allowsButton(view: PluginView, id: string, dialog?: PanelSpec): boolean {
  const matches = (b: { id: string }) => b.id === id;
  return view.buttons.some(matches) || view.shortcuts.some(matches)
    || view.panels.some(p => p.buttons?.some(matches)) || !!dialog?.buttons?.some(matches);
}

/** Even after server validation, check ownership, grants and user intent before rendering or proposing changes. */
export function assertReply(manifest: PluginManifest, reply: RunResult, revision: string, event: EventName): void {
  const grants = new Set(manifest.permissions);
  function requireGrant(cap: Capability) {
    if (!grants.has(cap)) throw new Error('插件试图使用未授权的能力。');
  }
  if (revision !== reply.revision) throw new Error('插件已变更，本次结果已丢弃。');
  const { view, subscriptions, actions } = reply;
  if (view.buttons.length || view.panels.length || view.shortcuts.length) requireGrant('ui');
  if (view.theme) {
    requireGrant('theme');
    if (!manifest.types.includes('theme')) throw new Error('此插件未声明主题类型。');
  }
  if (subscriptions.length) requireGrant('events');
  if (reply.logs.length) requireGrant('debug');
  if (Object.keys(reply.storage).length) requireGrant('storage');
  if (event === 'mediaResult') requireGrant('media');
  if (event === 'modelResult') requireGrant('model');
  if (subscriptions.some(s => !['theme', 'character', 'session', 'message'].includes(s))) {
    throw new Error('插件订阅了不支持的事件。');
  }
  if (actions.length > 8) throw new Error('插件一次提出的操作过多。');
  let requested = false;
  for (const action of actions) {
    if (!Object.hasOwn(operation, action.type)) throw new Error('插件提出了不支持的操作。');
    requireGrant(operation[action.type]);
    if (action.type === 'ui.dialog' || action.type === 'ui.toast') continue;
    if (event !== 'action' || requested) throw new Error('每次点击只能提出一项操作。');
    requested = true;
  }
}
