// 新手教程文案表(v2 场景式启航,2026-12):全仓唯一一份教程与关于页速查卡数据源。
// 所有 nav / navLabel 与 SettingsHub.vue 保持逐字一致,由 `tools/check-tutorial.mjs` 机检护航。
import type { SettingsNavRequest, TutorialStepId } from '../onboarding';

/** 一步的文案 */
export interface StepCopy {
  title: string;
  /** 精炼事实句(分步向导与关于页场景速查卡共用) */
  lines: string[];
  /** 跳转落点;非空时带「带我去设置」按钮 */
  nav?: SettingsNavRequest;
  /** 该落点在综合设置里的真实显示名(由 check-tutorial.mjs 校验) */
  navLabel?: string;
  /** 仅在向导里展示的一句行动引导 */
  tourNote?: string;
}

export const STEP_COPY: Record<TutorialStepId, StepCopy> = {
  'r-start': {
    title: '第一步：导入角色卡与开场',
    lines: [
      '桌面点左栏底部「导入角色卡」（手机点底部「角色库」抽屉），支持 PNG 角色卡与 JSON，角色卡内嵌世界书与正则会自动导入。',
      '左栏顶部可「搜索角色」、切换排序、打开宽屏「书架」展厅或右键/长按置顶与编辑提示词；多开场角色在顶栏点「开场」即可切换。',
      '已有的酒馆预设、世界书、正则或技能可到「综合设置 › 数据与记忆 › 综合导入 / 导出」一次打包导入。',
    ],
  },
  's-api': {
    title: '连上主模型与全局副 API',
    lines: [
      '在「连接配置」填入 BASE URL / API KEY / MODEL 并保存，顶部速览卡可直接切换默认主模型；温度、上下文与预算参数可在「生成与预算」调节。',
      '多套模型可在「连接配置」集中管理，并把便宜快捷的模型设为「全局默认副 API」——配一次，记忆表、会话压缩、小手机与生图提词全部自动共用。',
      '使用公益站担心偷换模型或漂移时，可在「防止谷歌PG路由」开启检测与保缓存微扰。',
    ],
    nav: { kind: 'section', section: 'connections' },
    navLabel: '连接与模型 · 连接配置',
    tourNote: '现在可以先填好主模型并测试连通；点右下角浮条「继续教程」即可随时回来。',
  },
  's-sync': {
    title: '电脑 ↔ 手机多端一键同步',
    lines: [
      '在「数据与记忆 › 多端同步」里，同 Wi-Fi 下电脑开启局域网同步主机，手机点「扫描附近设备」核对 6 位配对码即可双向增量同步角色卡、聊天记录、世界书、面具与插画。',
      '也支持标准 WebDAV（坚果云 / 飞牛 NAS 等）；同步前自动备份本地库，且绝不覆盖本机 API 密钥。',
    ],
    nav: { kind: 'section', section: 'sync' },
    navLabel: '数据与记忆 · 多端同步',
  },
  's-android-exec': {
    title: '执行器等级（Android）',
    lines: [
      'Android 环境通过执行器等级进行权限区分：沙箱档 / Shizuku（ADB 权限）/ ROOT 提权，默认安全沙箱无需额外配置。',
      '「执行审计」按风险等级记录每一次命令执行。',
    ],
    nav: { kind: 'section', section: 'exec' },
    navLabel: 'Agent 与任务 · 授权与命令执行',
  },
  'r-display': {
    title: '卡片显示、多面具与发送兜底',
    lines: [
      '卡片缺状态栏或排版时打开顶栏「HTML」（安全 HTML 渲染，按卡记忆）；界面按钮点不动时点「JS 禁用」确认授权即可生效。',
      '在「酒馆与创作 › 用户设定与面具」可建多套主角人设面具，并在聊天顶栏「⋯」菜单为每张卡单独绑定，换卡自动切身份。',
      '遇到网络波动发送失败时，草稿会稳稳留在输入框里，对话区顶部可直接点重试或续写截断回复。',
    ],
    nav: { kind: 'section', section: 'userPersona' },
    navLabel: '酒馆与创作 · 用户设定与面具',
  },
  'r-memory': {
    title: '长剧不失忆：记忆表与会话压缩',
    lines: [
      '聊天顶栏「⋯」或手机「工具箱」点「记忆与压缩」，可同时管理跨会话长期记忆、结构化记忆表（角色/关系/服饰/背包/地点/事件，随楼层回溯自动回滚）与可视化会话压缩。',
      '会话压缩支持副 API 摘要、直接手动编辑总结、大总结归档与一键撤销恢复原文；顶栏「⋯」最上方可随时看当前上下文与缓存命中率。',
      '在「⋯」里还可打开「剧情分支树」管理多条剧情线，或一键导出干净的 HTML / Markdown 阅读版。',
    ],
    nav: { kind: 'panel', panel: 'memory' },
    navLabel: '数据与记忆 · 记忆库与压缩',
  },
  'r-play': {
    title: '沉浸玩法：生图画廊、语音、群聊与小手机',
    lines: [
      '在「生图工作台」配置生图引擎后，每条回复都可一键配图或框选精绘，全部作品收纳在「艺术画廊」并支持图文书页导出（手机端已自动防污染系统相册）。',
      '在「外观与体验 › 语音朗读 TTS」绑定角色专属音色后，点击回复上的「朗读」即可开口说话。',
      '点侧栏或「⋯」里的「多角色群聊」可把 2 位以上角色拉进同场点将接话；点「剧情小手机」可在独立沙盒里刷剧情朋友圈、偷看角色内心日记或生成番外小剧场。',
    ],
    nav: { kind: 'section', section: 'imageGen' },
    navLabel: '酒馆与创作 · 生图工作台',
  },
  't-start': {
    title: '任务模式：下达目标与导入附件',
    lines: [
      '桌面左栏顶部切换到「任务」（手机在底部导航切换），在「下达目标」写下需求并选择执行模式（三段式 / 单 Agent / 多 Agent / 先规划后批准 / 团队协作 / 自定义流程）。',
      '左下角「导入附件」可多选文件随任务提交（单任务最多 10 个、单文件 25MB），任务详情「任务附件」区可随时管理。',
    ],
  },
  't-board': {
    title: '任务工作台、过程三档与 Agent 面板',
    lines: [
      '「任务工作台」集中呈现「计划步骤」「子任务执行」「流程步骤进度」「最终计划」「对话记录」与「交付校验」，未完成或占位步骤会如实标为「部分完成」。',
      '顶栏可在「步骤 / 全消息 / 压缩」三档切换执行过程视图（默认档在「界面」设置），右侧「AGENT」面板含「Agent 状态」与「调用情况」两块页签。',
    ],
  },
  't-flow': {
    title: '自定义流程、工作区与授权闸门',
    lines: [
      '在「Agent 与任务 › 执行流程」可用画布或列表编排多节点调用链，在任务模式绑定「自定义流程」冻结执行；绑定本地工作区后可看文件 diff 与一键回滚。',
      '在「授权与命令执行」按「严格 / 宽松 / 放行」三档管理文件与命令权限，敏感工具可加入「始终需授权」；「MCP 服务」「扩展资产库」与三大能力包均按需开启。',
    ],
    nav: { kind: 'section', section: 'flow' },
    navLabel: 'Agent 与任务 · 执行流程',
  },
};

/** 关于页「场景速查卡」段落:标题 + 来源步骤 + 可选一键直达落点 */
export interface AboutSectionCopy {
  heading: string;
  steps: TutorialStepId[];
  extraLines?: string[];
  nav?: SettingsNavRequest;
  navLabel?: string;
}

export const ABOUT_SECTIONS: AboutSectionCopy[] = [
  {
    heading: '快速上手 · 导入角色卡、书架与预设',
    steps: ['r-start'],
    nav: { kind: 'panel', panel: 'importBundle' },
    navLabel: '综合导入 / 导出',
  },
  {
    heading: '连接主模型、全局副 API 与路由体检',
    steps: ['s-api'],
    nav: { kind: 'section', section: 'connections' },
    navLabel: '去配连接与模型',
  },
  {
    heading: '电脑 ↔ 手机多端增量同步',
    steps: ['s-sync'],
    nav: { kind: 'section', section: 'sync' },
    navLabel: '去开多端同步',
  },
  {
    heading: '卡片渲染（HTML / JS）与多面具人设',
    steps: ['r-display'],
    nav: { kind: 'section', section: 'userPersona' },
    navLabel: '去配用户面具',
  },
  {
    heading: '长剧防失忆 · 记忆表、会话压缩与分支树',
    steps: ['r-memory'],
    nav: { kind: 'panel', panel: 'memory' },
    navLabel: '打开记忆库与压缩',
  },
  {
    heading: '沉浸玩法 · 生图画廊、语音、群聊与小手机',
    steps: ['r-play'],
    nav: { kind: 'section', section: 'imageGen' },
    navLabel: '打开生图工作台',
  },
  {
    heading: 'AI 任务模式、工作台与自定义流程',
    steps: ['t-start', 't-board', 't-flow'],
    nav: { kind: 'section', section: 'flow' },
    navLabel: '去配执行流程',
  },
  {
    heading: '快捷键与实用小技巧',
    steps: [],
    extraLines: [
      'Enter 发送，Shift+Enter 换行；输入「/」触发命令联想；右键或长按角色卡可置顶与编辑提示词。',
      '技能 / 流程 / 插件 / 预设正则统一收在「Agent 与任务 › 扩展资产库」；「默认模式」与主题配色可在「外观与体验 › 界面」随时切换。',
    ],
  },
];

export const ABOUT_OMIT: { id: TutorialStepId; reason: string }[] = [
  { id: 's-android-exec', reason: 'Android 专属执行器档位，Windows 侧关于页不讲' },
];

export function aboutSectionLines(section: AboutSectionCopy): string[] {
  const fromSteps = section.steps.flatMap((id) => STEP_COPY[id].lines);
  return [...fromSteps, ...(section.extraLines ?? [])];
}
