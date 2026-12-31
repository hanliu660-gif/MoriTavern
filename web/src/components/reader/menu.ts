import type { useChatTopbarController } from '../chat/useChatTopbarController';
import type { SettingsSectionKey } from '../../onboarding';
import { enterSafeMode, exitSafeMode, safeModeActive } from '../../composables/useSafeMode';

export type Chat = ReturnType<typeof useChatTopbarController>;
export interface MenuAction {
  label: string;
  icon: string;
  run: () => void;
  disabled?: boolean;
  detail?: string;
  danger?: boolean;
}

export function menuActions(chat: Chat, theme: () => void, greeting: () => void, toggleHtml: () => void) {
  const { store } = chat;
  const noRole = !store.currentCharacterId;
  const noSession = !store.currentSessionId;
  const busy = store.generating || store.loadingHistory || store.chatUnavailable;
  const setting = (key: SettingsSectionKey) => () => {
    store.openSettingsAt(key);
  };
  const item = (icon: string, label: string, run: () => void, disabled = false, detail = ''): MenuAction =>
    ({ icon, label, run, disabled, detail });
  // 工具箱沿用 model，旧收藏和快捷栏无需迁移。
  const connections = item('cpu', '模型与回复', setting('connections'), false, '选择模型，调整回复长度、风格和上下文');
  const mask = item('venetian-mask', '面具', setting('userPersona'), false, '设置自己的身份，或为当前角色指定面具');
  const diagnostics = item('terminal', '问题排查', () => store.openAgentPanel(), false, '生成状态、调用记录、事件日志与宏预览');
  return {
    characters: item('users-round', '角色库', () => store.openBookshelf()),
    character: item('contact', '角色档案', chat.openSessionSheet, noRole, '管理存档、导入与导出会话'),
    groupChat: item('users-round', '多角色群聊', () => store.openGroupChat()),
    worldBooks: item('book-open', '世界书', () => { store.worldBooksOpen = true; }),
    authorNote: item('feather', '作者注', chat.openAuthorNoteFromMenu, noSession, '本场要求，只对当前会话生效'),
    memory: item('brain', '记忆与压缩', () => store.openMemory(), false, '长期记忆、会话摘要、压缩与提取规则'),
    model: connections,
    connections,
    params: item('sliders-horizontal', '回复设置', setting('api')),
    advanced: item('settings-2', '回复设置', setting('api')),
    budget: item('gauge', '上下文与缓存', chat.openCacheHealth),
    scripts: item('code-xml', '脚本与正则', () => { store.scriptsOpen = true; }, false, '管理规则和脚本。角色卡授权单独设置'),
    quickReplies: item('zap', '快速回复', setting('quickReplies')),
    phoneSim: item('smartphone', '剧情小手机', () => store.openPhoneSim(), noSession, '打开后可查看主线联动状态'),
    imageGallery: item('images', '艺术画廊', () => store.openImageGallery()),
    imageGen: item('image', '生图工作台', setting('imageGen')),
    voice: item('audio-lines', '语音朗读', setting('tts')),
    sessions: item('history', '切换会话', () => { chat.sessionSheetOpen.value = true; }, noRole),
    branch: item('git-branch', '剧情分支', chat.openBranchTreeFromMenu, noRole),
    backup: item('archive', '导入与导出', () => { store.importBundleOpen = true; }),
    import: item('folder-input', '导入角色卡', () => window.dispatchEvent(new Event('kedai:open-character-import'))),
    new: item('message-circle-plus', '新建会话', () => store.newSession(), noRole || busy),
    rename: item('pencil', '重命名会话', chat.onRenameCurrentSession, noSession || busy),
    greeting: item('rotate-ccw', '更换开场', greeting, noSession || busy, '已有剧情时保留原会话，确认后另开会话'),
    clear: { ...item('trash-2', '清空当前会话', chat.onClearCurrentSession, noSession || busy || !store.messages.length), danger: true },
    promptInspector: item('scan-eye', '查看本次请求', () => { chat.promptInspectorOpen.value = true; }, noSession, '只读组成预览，不会发送消息或修改请求'),
    diagnostics,
    trace: diagnostics,
    audio: item('headphones', '音频播放器', chat.openAudioPlayerFromMenu),
    html: item('code', '角色卡 HTML 渲染', toggleHtml, safeModeActive.value,
      safeModeActive.value ? '安全模式下暂停显示' : chat.renderHtml.value ? '已开启' : '已关闭'),
    extensions: item('puzzle', '扩展管理', setting('extensions'), false, '导入、管理和制作酒馆插件'),
    permission: item('shield-check', '角色卡 JS', chat.confirmScriptAuthorization, noRole, chat.currentScriptAuthorized.value ? '已授权' : '未授权'),
    jsonl: item('file-down', '导出酒馆聊天记录', chat.exportJsonlFromMenu, noSession, 'JSONL · 用于迁移，可导入聊天记录'),
    book: item('book-open-text', '导出阅读版', () => chat.exportCleanFromMenu('html'), noSession, 'HTML · 只读分享'),
    markdown: item('file-text', '导出阅读版', () => chat.exportCleanFromMenu('md'), noSession, 'Markdown · 只读分享'),
    theme: item('palette', '阅读主题与显示', theme),
    ui: item('sliders-horizontal', '通知与工具', setting('ui')),
    data: item('database', '数据与备份', setting('data'), false, '本机备份与恢复、多端同步、导入与导出、存储管理'),
    sync: item('cloud', '多端同步', setting('sync')),
    tutorial: item('book-open', '教程', setting('tutorial'), false, '新手引导与使用指南'),
    about: item('info', '关于', setting('about'), false, '版本信息、作者与软件许可'),
    safeMode: item('shield-check', safeModeActive.value ? '退出安全模式' : '进入安全模式',
      () => safeModeActive.value ? exitSafeMode() : enterSafeMode(),
      false, '临时停用角色卡 HTML 和脚本渲染，排查卡顿'),
    updates: item('refresh-cw', '检查更新', setting('updates')),
    embedding: item('brain-circuit', '向量化模型', setting('embedding')),
    optimize: item('gauge', '上下文诊断', () => { store.optimizeOpen = true; }),
    exit: item('arrow-left', '退出酒馆', () => { store.exitConfirmOpen = true; }),
    mask, masks: mask,
  };
}

export const sections = {
  preset: ['预设', 'scroll-text'],
  settings: ['设置', 'settings'],
  pins: ['编辑常用', 'star'],
  summary: ['剧情回顾', 'notebook-pen'],
  scriptPanel: ['脚本面板', 'puzzle'],
  manage: ['会话管理', 'message-square-text', 'rename sessions branch character greeting clear'],
  export: ['导出与分享', 'file-down', 'book markdown jsonl'],
} as const;

// 分类只是页内标题。搜索和目录共用同一批入口，避免再次跳到设置首页。
export const settingsGroups = [
  ['模型与生成', 'cpu', 'connections budget imageGen voice'],
  ['角色与创作', 'book-user', 'character mask groupChat preset worldBooks authorNote quickReplies scripts'],
  ['外观与体验', 'star', 'theme ui mobile custom'],
  ['扩展与工具', 'puzzle', 'extensions phoneSim imageGallery promptInspector'],
  ['数据与记忆', 'database', 'data import memory embedding'],
  ['帮助与应用', 'info', 'tutorial diagnostics safeMode updates about leave'],
].map(([title, icon, ids]) => ({ title, icon, ids: ids.split(' ') }));

// 工具箱用原稿短标题。设置与搜索仍保留业务全名和说明。
export const toolTitles: Record<string, string> = {
  extensions: '扩展管理', summary: '剧情回顾', model: '模型与回复',
  budget: '上下文与缓存', scriptPanel: '脚本面板', scripts: '正则与脚本',
  imageGallery: '画廊', sessions: '历史会话', promptInspector: '请求预览',
};
export const settingTitles: Record<string, string> = {
  theme: '阅读主题', custom: '自定义快捷栏',
  promptInspector: '请求预览', imageGallery: '画廊',
};

export const toolGroups = [
  ['角色与身份', 'characters character mask groupChat'],
  ['剧情与记忆', 'worldBooks authorNote memory summary'],
  ['预设与生成', 'preset model budget'],
  ['扩展与玩法', 'extensions scriptPanel scripts quickReplies phoneSim imageGallery imageGen voice'],
  ['存档与分支', 'sessions branch data'],
  ['资源与文件', 'import audio'],
  ['检查与调试', 'promptInspector diagnostics'],
];

// 搜索可以带人找到管理页，不在结果中直接提供清空、重置或切换渲染。
export function searchableActions(_items: Record<string, MenuAction>) {
  const nested = new Set(['backup', 'sync', 'exit', 'greeting', 'clear', 'optimize']);
  return [...new Set([
    ...toolGroups.flatMap(group => group[1].split(' ')),
    ...settingsGroups.flatMap(group => group.ids), 'settings', 'theme', 'new', 'manage',
    'export', 'custom', 'leave',
  ].map(key => key === 'model' ? 'connections' : key).filter(key => !nested.has(key)))];
}

export function quickLabel(item: Pick<import('../../utils/quickBar').QuickBarItem, 'kind' | 'label' | 'autoSend'>) {
  if (item.kind !== 'prompt') return item.label;
  return item.label + (item.autoSend ? ' · 立即发送' : ' · 填入草稿');
}

export function messageActions(role: string, last: boolean, allowRegenerate = true) {
  const list = [['copy', '复制本条', 'copy'], ['edit', '只改文字', 'pencil'], ['fork', '从这里开分支', 'git-branch']];
  if (role === 'user') list.push(['resend', last ? '重新发送' : '从这里分支重发', 'send']);
  if (role === 'assistant') {
    if (allowRegenerate) list.push(['regenerate', last ? '再生成一版' : '删除后文并重新生成', 'rotate-ccw']);
    if (last) list.push(['continue', '接着写', 'feather']);
    list.push(['illustrate', '为本条剧情配图', 'image']);
  }
  return [...list, ['remove', '删除本条', 'trash-2']];
}
