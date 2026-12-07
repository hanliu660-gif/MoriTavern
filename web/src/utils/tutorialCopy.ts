// 新手教程文案表(v3 场景式启航,2026-12):全仓唯一一份教程与关于页速查卡数据源。
// 所有 nav / navLabel 与 SettingsHub.vue 保持逐字一致,由 `tools/check-tutorial.mjs` 机检护航。
import type { SettingsNavRequest, TutorialStepId } from '../onboarding';

/** 一步的文案 */
export interface StepCopy {
  title: string;
  /** 精炼要点(分步向导与关于页场景速查卡共用) */
  lines: string[];
  /** 跳转落点;非空时带「带我去设置」按钮 */
  nav?: SettingsNavRequest;
  /** 该落点在综合设置里的真实显示名(由 check-tutorial.mjs 校验) */
  navLabel?: string;
  /** 仅在向导里展示的一句行动引导 */
  tourNote?: string;
}

export const STEP_COPY: Record<TutorialStepId, StepCopy> = {
  'q-card': {
    title: '怎么导角色卡（单卡导入 / ST & TT 搬家）',
    lines: [
      '单张导卡：点左栏底部「导入角色卡」（手机在底栏「角色库」抽屉里），直接选 PNG / CHARX / JSON，导入后自动选中并解析内嵌世界书与正则。',
      '批量搬家：点下方「带我去设置」进「综合导入 / 导出」，支持 SillyTavern、TauriTavern（TT）与 SillyDroid 备份 ZIP 一键迁入，绝不读取密钥。',
    ],
    nav: { kind: 'panel', panel: 'importBundle' },
    navLabel: '数据与记忆 · 综合导入 / 导出',
    tourNote: '老酒馆 / TT 玩家可直接点「带我去设置」导入备份 ZIP，完事点右下角「继续教程」。',
  },
  'q-preset': {
    title: '怎么导预设（全局预设 / 单卡专属）',
    lines: [
      '点下方「带我去设置」进「酒馆与创作 › 提示词注入」，点击导入即可载入 ST / TT 预设 JSON，一键启用为全局默认预设。',
      '想给某张角色卡单独绑不同预设时，打开聊天顶栏右侧「⋯」→「当前角色专属预设」直接锁定，不影响其他角色。',
    ],
    nav: { kind: 'section', section: 'prompt' },
    navLabel: '酒馆与创作 · 提示词注入',
  },
  'q-api': {
    title: '怎么填 API 与选模型（支持四协议直连）',
    lines: [
      '点下方「带我去设置」进「连接与模型 › 连接配置」，按接口选择协议（OpenAI Chat / Responses / Anthropic Claude / Google Gemini 原生），填好接口地址（Base URL）与 API Key，点「刷新列表」选模型并保存。',
      '点「测试默认连接」显示连通后，回到主界面直接发消息就能起飞；聊天顶栏点「透视」可实时核对发给模型的完整提示词。',
    ],
    nav: { kind: 'section', section: 'connections' },
    navLabel: '连接与模型 · 连接配置',
    tourNote: '现在就可以先填好 API 并测试连通，点右下角「继续教程」回到下一步。',
  },
  'q-plugin': {
    title: '扩展与皮肤在哪装（高频四件套开箱免装）',
    lines: [
      '酒馆助手垫片、EJS 提示词模板、结构化记忆表格与剧情小手机已原生开箱内置，无需手装插件直接生效。',
      '如需安装第三方皮肤、挂件或技能流程，点下方「带我去设置」进「Agent 与任务 › 扩展资产库」，在「扩展与皮肤工坊」支持 .zip 离线包与免 Git 仓库链接一键直装。',
    ],
    nav: { kind: 'panel', panel: 'assets' },
    navLabel: 'Agent 与任务 · 扩展资产库',
  },
  'q-regex': {
    title: '正则在哪改（前端卡按钮点不动看这里）',
    lines: [
      '想新增、开关或修改全局/单卡正则脚本，点下方「带我去设置」进「酒馆与创作 › 正则与脚本」即可直接编辑与导入导出。',
      '遇到带状态栏或交互界面的前端卡：打开聊天顶栏「HTML」即可显示界面；按钮点不动时再点旁边的「JS 禁用」授权即生效。',
    ],
    nav: { kind: 'panel', panel: 'scripts' },
    navLabel: '酒馆与创作 · 正则与脚本',
  },
  'r-start': {
    title: '第一步：导入角色卡与开场',
    lines: [
      '点左栏「导入角色卡」（手机在「角色库」抽屉），支持 PNG V2/V3、CHARX 与 JSON，内嵌世界书与正则自动解析；多开场角色在顶栏点「开场」随时切换。',
      '老酒馆玩家可直接打开「综合设置 › 数据与记忆 › 综合导入 / 导出」，一键只读扫描本机 SillyTavern 目录或上传官方备份 ZIP，7 大类资产（角色卡、聊天记录、世界书、12 锚点预设、正则、快速回复、人设面具）一步迁入，且支持 7 类原生双向导出。',
      '左栏顶部可「搜索角色」、切宽屏「书架」展厅，右键或长按角色卡可置顶与快速编辑。',
    ],
  },
  's-api': {
    title: '连上主模型与全局副 API',
    lines: [
      '在「连接配置」填好接口地址、API Key 与模型后，顶部「当前默认主模型」速览卡可一眼切换默认连接与模型；采样与上下文在「生成与预算」调节。',
      '多套模型可收进连接池统一管理，并选一套便宜快捷的模型设为「全局默认副 API」——配一次，记忆表、会话压缩、小手机与生图提词自动共用。',
      '使用公益站担心偷换模型或缓存失效时，可在「防止谷歌PG路由」开启体检与保缓存护卫。',
    ],
    nav: { kind: 'section', section: 'connections' },
    navLabel: '连接与模型 · 连接配置',
    tourNote: '现在可以先配好默认主模型并测试连通；点右下角浮条「继续教程」随时回到下一步。',
  },
  's-sync': {
    title: '电脑 ↔ 手机多端一键同步',
    lines: [
      '同 Wi-Fi 下在「数据与记忆 › 多端同步」开启电脑端主机，手机点「扫描附近设备」核对 6 位配对码即可双向增量同步角色卡、聊天、世界书、面具与画廊。',
      '也支持标准 WebDAV（坚果云 / NAS 等）；同步前自动备份本地库，绝不覆盖本机密钥。',
    ],
    nav: { kind: 'section', section: 'sync' },
    navLabel: '数据与记忆 · 多端同步',
  },
  's-android-exec': {
    title: '执行器等级（Android）',
    lines: [
      'Android 端提供安全沙箱 / Shizuku（ADB）/ ROOT 三档执行器等级，默认安全沙箱无需额外配置。',
      '所有命令按风险等级记入「执行审计」，随时可回溯。',
    ],
    nav: { kind: 'section', section: 'exec' },
    navLabel: 'Agent 与任务 · 授权与命令执行',
  },
  'r-display': {
    title: '前端卡渲染、多面具与发送兜底',
    lines: [
      '状态栏或排版异常时打开顶栏「HTML」（安全 HTML 渲染，按卡记忆）；卡片按钮点不动时点「JS 禁用」授权即可生效。',
      '在「酒馆与创作 › 用户设定与面具」可建多套主角面具，并在顶栏「⋯」按角色卡单独锁定，换卡自动切身份。',
      '断网或超时失败时草稿保留在输入框，顶栏一键重试或续写截断回复。',
    ],
    nav: { kind: 'section', section: 'userPersona' },
    navLabel: '酒馆与创作 · 用户设定与面具',
  },
  'r-memory': {
    title: '长剧不失忆：记忆表、压缩与缓存护卫',
    lines: [
      '聊天顶栏「⋯」打开「记忆库与压缩」，同屏管理跨会话长期记忆、结构化记忆表（角色/关系/服饰/背包/地点/事件，随回溯自动回滚）与可视化会话压缩。',
      '内置通用前缀缓存护卫自动稳定静态提示词与世界书顺序，顶栏可实时查看上下文占用与缓存命中率。',
      '在「⋯」还可打开「剧情分支树」切换多线剧情，或一键导出干净的 HTML / Markdown 阅读版。',
    ],
    nav: { kind: 'panel', panel: 'memory' },
    navLabel: '数据与记忆 · 记忆库与压缩',
  },
  'r-play': {
    title: '沉浸玩法：生图画廊、语音、群聊与小手机',
    lines: [
      '在「生图工作台」接好 5 大引擎之一，每条回复都可一键配图或框选精绘，作品自动入「艺术画廊」（手机端自动防污染系统相册）。',
      '在「外观与体验 › 语音朗读 TTS」绑定角色专属音色后，点击回复即可开口朗读。',
      '「多角色群聊」支持多位角色同场点将接话；「剧情小手机」可在沙盒里刷剧情朋友圈、看角色日记与番外小剧场。',
    ],
    nav: { kind: 'section', section: 'imageGen' },
    navLabel: '酒馆与创作 · 生图工作台',
  },
  't-start': {
    title: '任务模式：下达目标与导入附件',
    lines: [
      '左栏顶部切到「任务」（手机在底部导航），在「下达目标」写下需求并选执行模式（三段式 / 单 Agent / 多 Agent / 先规划后批准 / 团队协作 / 自定义流程）。',
      '点「导入附件」可随任务提交多个文件（单任务最多 10 个、单文件 25MB），详情页「任务附件」随时可查。',
    ],
  },
  't-board': {
    title: '任务工作台、过程三档与 Agent 面板',
    lines: [
      '「任务工作台」集中展示「计划步骤」「子任务执行」「流程步骤进度」「最终计划」「对话记录」与「交付校验」，未完成步骤会如实标为「部分完成」。',
      '顶栏可在「步骤 / 全消息 / 压缩」三档切换过程视图，右侧「AGENT」面板含「Agent 状态」与「调用情况」两页签。',
    ],
  },
  't-flow': {
    title: '自定义流程、工作区与授权闸门',
    lines: [
      '在「Agent 与任务 › 执行流程」编排多节点调用链并绑定到「自定义流程」；关联工作区后可审阅文件 diff 与一键回滚。',
      '在「授权与命令执行」按「严格 / 宽松 / 放行」三档管理命令权限，敏感工具可设为「始终需授权」；「MCP 服务」「扩展资产库」与能力包均按需开启。',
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
    heading: '快速玩酒馆 · 5 步起飞速查（导卡 · 导预设 · 填 API · 插件 · 正则）',
    steps: ['q-card', 'q-preset', 'q-api', 'q-plugin', 'q-regex'],
    nav: { kind: 'section', section: 'connections' },
    navLabel: '去填 API 连接',
  },
  {
    heading: 'SillyTavern 一键迁入、导卡与双向导出',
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
    heading: '长剧防失忆 · 记忆表、压缩与缓存护卫',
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
