// 新手教程文案表(v4 双模式统一精简版):全仓唯一一份教程与关于页速查手册数据源。
// 角色扮演 5 步 + 任务工作台 4 步（各一套、零重复）；nav / navLabel 由 `tools/check-tutorial.mjs` 机检护航。
import type { SettingsNavRequest, TutorialStepId } from '../onboarding';

/** 一步的文案 */
export interface StepCopy {
  title: string;
  /** 精炼要点(分步向导与关于页速查手册共用) */
  lines: string[];
  /** 跳转落点;非空时带「带我去设置」按钮 */
  nav?: SettingsNavRequest;
  /** 该落点在综合设置里的真实显示名(由 check-tutorial.mjs 校验) */
  navLabel?: string;
  /** 仅在向导里展示的一句行动引导 */
  tourNote?: string;
}

export const STEP_COPY: Record<TutorialStepId, StepCopy> = {
  'r-card': {
    title: '导入角色卡 / 一键搬家',
    lines: [
      '单张导卡：点左栏底部「导入角色卡」（手机点左上角菜单打开侧栏），支持 PNG V2/V3、CHARX 与 JSON，内嵌世界书与正则自动解析；多开场角色在顶栏「开场」随时切换。',
      '整包搬家：进入「综合导入 / 导出」可一键迁入 SillyTavern、TauriTavern（TT）与 SillyDroid 备份 ZIP（支持 7 类双向原生导出，绝不读取密钥）。',
    ],
    nav: { kind: 'panel', panel: 'importBundle' },
    navLabel: '数据与记忆 · 综合导入 / 导出',
    tourNote: '已有酒馆或 TT 备份包可直接点右侧按钮迁入，完成后点右下角「继续教程」。',
  },
  's-api': {
    title: '连接主模型与全局副 API',
    lines: [
      '在「连接配置」选择接口协议（OpenAI Chat / Responses / Claude / Gemini 原生），填好接口地址与 API Key 后点「刷新列表」选主模型并测试连通。',
      '可把一套轻量模型设为「全局默认副 API」，记忆表、会话压缩、小手机与生图提词自动共用；公益站可在「渠道体检」开启只读 6 维检测，聊天顶栏「透视」可核对实际发包。',
    ],
    nav: { kind: 'section', section: 'connections' },
    navLabel: '连接与模型 · 连接配置',
    tourNote: '现在可以先配好默认主模型并测试连通，点右下角浮条「继续教程」回到下一步。',
  },
  'r-preset': {
    title: '预设、正则与前端交互卡',
    lines: [
      '在「提示词注入」导入 ST / TT 预设 JSON，预设自带正则会自动随预设切换生效；需给单张角色卡绑定不同预设或主角面具时，在聊天顶栏「⋯」里单独锁定。',
      '状态栏或前端交互卡排版异常时打开顶栏「HTML」（安全 HTML 渲染），按钮点不动时点旁边的「JS 禁用」完成授权；扩展、皮肤与正则在「扩展与插件」「正则与脚本」管理。',
    ],
    nav: { kind: 'section', section: 'prompt' },
    navLabel: '酒馆与创作 · 提示词注入',
  },
  'r-memory': {
    title: '长剧防失忆与沉浸玩法',
    lines: [
      '顶栏「⋯」打开「记忆库与压缩」，同屏管理跨会话记忆、结构化记忆表（随回溯自动回滚）与可视化压缩；同菜单可打开「剧情分支树」切换多线剧情或导出干净 HTML / Markdown 阅读版。',
      '在「酒馆与创作」与「外观与体验」可按需开启「用户设定与面具」「生图工作台」「语音朗读 TTS」「多角色群聊」与「剧情小手机」。',
    ],
    nav: { kind: 'panel', panel: 'memory' },
    navLabel: '数据与记忆 · 记忆库与压缩',
  },
  't-start': {
    title: '下达目标、附件与任务工作台',
    lines: [
      '左栏顶部切到「任务」，在「下达目标」写下需求并选择执行模式（三段式 / 单 Agent / 多 Agent / 先规划后批准 / 团队协作 / 自定义流程），可点「导入附件」随任务提交最多 10 个文件。',
      '「任务工作台」集中呈现「计划步骤」「子任务执行」「流程步骤进度」「最终计划」「对话记录」与「交付校验」，顶栏可切「步骤 / 全消息 / 压缩」三档视图，右侧看「Agent 状态 / 调用情况」。',
    ],
  },
  't-flow': {
    title: '自定义流程、工作区与安全授权',
    lines: [
      '在「执行流程」编排多节点调用链并绑定到「自定义流程」；关联工作区后可审阅文件 diff、导出 `.patch` 并一键回滚。',
      '在「授权与命令执行」按「严格 / 宽松 / 放行」三档管理权限，敏感工具可设为「始终需授权」；「MCP 服务」「扩展与插件」与能力包按需开启。',
    ],
    nav: { kind: 'section', section: 'flow' },
    navLabel: 'Agent 与任务 · 执行流程',
  },
  's-sync': {
    title: '电脑 ↔ 手机多端一键同步',
    lines: [
      '同 Wi-Fi 下在「多端同步」开启电脑主机，手机点「扫描附近设备」核对 6 位配对码即可双向增量同步角色卡、聊天、世界书、面具与画廊；也支持标准 WebDAV（同步前自动备份，绝不覆盖密钥）。',
    ],
    nav: { kind: 'section', section: 'sync' },
    navLabel: '数据与记忆 · 多端同步',
  },
  's-android-exec': {
    title: '执行器等级（Android）',
    lines: [
      'Android 端提供安全沙箱 / Shizuku（ADB）/ ROOT 三档执行器等级，默认安全沙箱无需额外配置；全部命令按风险等级记入审计日志。',
    ],
    nav: { kind: 'section', section: 'exec' },
    navLabel: 'Agent 与任务 · 授权与命令执行',
  },
};

/** 关于页「场景速查手册」段落:与双模式教程严格同源,零重复 */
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
    heading: '角色扮演 · 5 步上手',
    steps: ['r-card', 's-api', 'r-preset', 'r-memory', 's-sync'],
    stepCards: true,
  },
  {
    heading: '任务工作台 · 核心指南（共用上方连接与多端同步）',
    steps: ['t-start', 't-flow'],
    stepCards: true,
  },
  {
    heading: '快捷键与实用技巧',
    steps: [],
    extraLines: [
      'Enter 发送，Shift+Enter 换行；输入「/」触发命令联想；右键或长按角色卡可置顶、搜索角色或快速编辑。',
      '默认模式与配色可在「外观与体验 › 界面」随时切换；所有导出均会展示真实保存路径（桌面支持一键打开所在目录）。',
    ],
  },
];

export const ABOUT_OMIT: { id: TutorialStepId; reason: string }[] = [
  { id: 's-android-exec', reason: 'Android 专属执行器档位，桌面端关于页不讲' },
];

export function aboutSectionLines(section: AboutSectionCopy): string[] {
  const fromSteps = section.steps.flatMap((id) => STEP_COPY[id].lines);
  return [...fromSteps, ...(section.extraLines ?? [])];
}
