// 酒馆新手教程与关于页共用的步骤。
import type { SettingsNavRequest, TutorialStepId } from '../onboarding';

/** 一步的文案 */
export interface StepCopy {
  title: string;
  short: string;
  action?: string;
  /** 精炼要点(分步向导与关于页速查手册共用) */
  lines: string[];
  /** 跳转落点;非空时显示对应功能的操作按钮 */
  nav?: SettingsNavRequest;
  /** 该落点在综合设置里的真实显示名(由 check-tutorial.mjs 校验) */
  navLabel?: string;
  /** 仅在向导里展示的一句行动引导 */
  tourNote?: string;
}

export const STEP_COPY: Record<TutorialStepId, StepCopy> = {
  'r-card': {
    title: '想和谁聊天？',
    short: '角色卡',
    lines: [
      '角色卡里有角色的设定和开场白。选一张 PNG、JSON 或 CHARX 角色卡，就能把角色加入酒馆。',
      '手头没有角色卡？可以先用系统助手。已有酒馆备份，可迁入 SillyTavern 或 TauriTavern 的 ZIP 文件。',
    ],
    action: '迁入备份',
    nav: { kind: 'panel', panel: 'importBundle' },
    navLabel: '数据与记忆 · 数据与备份 · 导入导出',
  },
  's-api': {
    title: '连接你的模型',
    short: '模型连接',
    lines: [
      '点「新增连接」，填入服务商提供的接口地址、密钥和模型名。已有连接可直接编辑。',
      '点「测试连接」获取模型列表。选好默认连接和模型，再点「保存并应用」。',
      '测试通过只说明能读取列表。回到酒馆收到回复，才说明对话可用。真实请求可能收费。',
    ],
    action: '连接主模型',
    nav: { kind: 'section', section: 'connections' },
    navLabel: '模型与生成 · 模型与回复',
    tourNote: '也可以先进入酒馆，稍后在「设置」的「模型与连接」中配置。',
  },
  'r-preset': {
    title: '调整文风和角色卡效果',
    short: '预设与正则',
    action: '打开预设',
    lines: [
      '在「预设」导入酒馆预设 JSON，点选即可使用。预设决定发给模型的写作要求，附带的正则也会随之切换。',
      '在「脚本与正则」查看规则来源。只允许你信任的角色卡运行脚本。',
      '想安装插件或自己制作一个？打开「扩展管理」即可。',
    ],
    nav: { kind: 'section', section: 'prompt' },
    navLabel: '角色与创作 · 预设',
  },
  'r-memory': {
    title: '让故事接着上次继续',
    short: '剧情记忆',
    action: '打开记忆与压缩',
    lines: [
      '在「记忆与压缩」保存角色关系和重要约定。长篇对话还可以用记忆表和上下文压缩整理情节。',
      '想试试另一条结局？从对应消息创建分支，保留原来的剧情。',
    ],
    nav: { kind: 'panel', panel: 'memory' },
    navLabel: '数据与记忆 · 记忆与压缩',
  },
  's-sync': {
    title: '在另一台设备上接着读',
    short: '多端同步',
    action: '打开多端同步',
    lines: [
      '先分别备份两台设备的资料。在「多端同步」中，可以选择局域网配对或 WebDAV。',
      '核对设备、同步方向和内容，保存范围后再同步。选择镜像覆盖前，请确认哪一端要保留。',
    ],
    nav: { kind: 'section', section: 'sync' },
    navLabel: '数据与记忆 · 数据与备份 · 多端同步',
  },
};

/** 关于页「场景速查手册」段落:与新手教程共用步骤 */
export interface AboutSectionCopy {
  heading: string;
  steps: TutorialStepId[];
  /** true 时把每个 step 拆成带编号与独立直达按钮的紧凑条目 */
  stepCards?: boolean;
  extraLines?: string[];
  nav?: SettingsNavRequest;
  navLabel?: string;
}

export const ABOUT_SECTIONS: AboutSectionCopy[] = [
  {
    heading: '酒馆入门',
    steps: ['r-card', 's-api'],
    stepCards: true,
  },
  {
    heading: '进阶使用',
    steps: ['r-preset', 'r-memory', 's-sync'],
    stepCards: true,
  },
  {
    heading: '快捷键与实用技巧',
    steps: [],
    extraLines: [
      '在酒馆设置中搜索「管理面具」「生图工作台」「语音朗读」「多角色群聊」或「剧情小手机」，可以直达对应功能。',
      '点顶部的角色名可切换角色或会话，下次回来能从上次停下的地方继续。',
      '输入框中按 Shift+Enter 换行。打开酒馆设置，可以更换配色、调整生成参数和导出备份。',
    ],
  },
];

export const ABOUT_OMIT: { id: TutorialStepId; reason: string }[] = [];

export function aboutSectionLines(section: AboutSectionCopy): string[] {
  const fromSteps = section.steps.flatMap((id) => STEP_COPY[id].lines);
  return [...fromSteps, ...(section.extraLines ?? [])];
}
