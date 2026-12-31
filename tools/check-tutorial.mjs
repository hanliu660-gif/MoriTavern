#!/usr/bin/env node
// 指向正式阅读器的教程、速查和各平台设置分区必须一致。
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const WEB = path.join(ROOT, 'web', 'src');
const VERBOSE = process.argv.includes('--verbose');

const fails = [];
const infos = [];
const fail = (rule, msg) => fails.push(`[${rule}] ${msg}`);
const info = (msg) => infos.push(msg);

const read = (rel) => fs.readFileSync(path.join(WEB, rel), 'utf8');

// ===== 1. 真实界面名词表:教程引用的每个界面名,必须在指定源文件里找得到该字面 =====
// 改名/删按钮 = 这里红。`file` 相对 web/src,`term` 是屏幕上真实的字(逐字)。
// 短词或有歧义(同名字串也出现在 tooltip / 注释里)时给 `re`(按 m 标志匹配源文件),
// 把断言钉在「它真的是一个渲染出来的标签」上——`re` 存在时 `term` 只用于报错文案。
const menuFile = 'components/reader/menu.ts';
const UI_NOUNS = [
  ...['世界书', '模型与回复', '快速回复', '预设', '扩展管理',
    '导入角色卡', '面具', '生图工作台', '语音朗读', '多角色群聊', '剧情小手机', '教程', '关于', '检查更新',
    '数据与备份', '多端同步', '向量化模型', '记忆与压缩', '角色卡 JS', '脚本与正则',
    '问题排查', '角色与创作', '帮助与应用', '数据与记忆', '扩展与工具', '外观与体验', '模型与生成',
  ].map(term => ({term, file: menuFile})),
  { term: '回复设置', file: 'components/reader/ReaderSection.vue', re: 'data-model-tab="api".*>回复设置<' },
  { term: '事件日志', file: 'components/AgentPanel.vue' },
  { term: '宏预览', file: 'components/AgentPanel.vue' },
  { term: '导入导出中心', file: 'components/ImportBundleModal.vue', re: 'title="导入导出中心"' },
  { term: '记忆与压缩', file: 'components/MemoryModal.vue', re: 'reader-title="记忆与压缩"' },
  { term: '角色库和会话', file: 'components/reader/Volume.vue', re: 'aria-label="角色库和会话"' },
  { term: '设置', file: 'components/reader/Pages.vue', re: 'class="settingsShelf"' },
  { term: '多端同步', file: 'components/settings/settingsRoutes.ts' },
  { term: '扩展管理', file: 'components/extensions/ExtensionManager.vue' },
];
const RETIRED_LABELS = ['渠道体检', '生成与预算', '关于与教程', '提示词注入', '文风与创作', '契约编辑', '剧情变量契约', '预设导入', '楼层位置', '技能库', '综合导入 / 导出', '数据管理',
  '任务模式', '任务工作台', '授权与命令执行', '团队协作', '命令执行', 'MCP 服务', '编码能力包'];

const routes = await import(pathToFileURL(path.join(WEB, 'components/settings/settingsRoutes.ts')).href);
const inline = await import(pathToFileURL(path.join(WEB, 'components/settings/inlinePanels.ts')).href);
// 与运行时测试互补，按真实菜单 id 和分组读标题。未知导航形状不能默认为成功。
function readNavigation() {
  const text = read(menuFile);
  const shelf = text.slice(text.indexOf('export const settingsGroups = ['), text.indexOf('export const toolTitles'));
  const groups = new Map();
  const groupTitles = new Set();
  for (const [, group, ids] of shelf.matchAll(/\['([^']+)',\s*'[^']+',\s*'([^']+)'\]/g)) {
    groupTitles.add(group);
    for (const id of ids.split(' ')) {
      if (groups.has(id)) fail('R2', '重复的菜单项 ' + id);
      groups.set(id, group);
    }
  }
  if (groupTitles.size !== 6) fail('R2', '阅读器设置须包含六个分组');
  const labels = new Map([...text.matchAll(/(?:^    |^  const )(\w+)(?:: | = )item\('[^']+', '([^']+)'/gm)]
    .map(([, id, label]) => [id, label]));
  const pages = text.slice(text.indexOf('export const sections = {'), text.indexOf('export const settingsGroups = ['));
  for (const [, id, label] of pages.matchAll(/^  (\w+): \['([^']+)',/gm)) labels.set(id, label);
  const sections = new Map();
  for (const [key, id] of Object.entries(routes.sectionItems)) {
    const label = labels.get(id);
    if (!groups.has(id) || !label) fail('R2', '业务分区缺少真实菜单项 ' + key);
    else if (routes.isDataTab(key) && !routes.dataTabs[key]) fail('R2', '缺少资料页签标题 ' + key);
    else sections.set(key, groups.get(id) + ' · ' + label + (routes.isDataTab(key) ? ' · ' + routes.dataTabs[key] : ''));
  }
  const actions = new Map();
  for (const key of Object.keys(inline.INLINE_PANEL_FLAG)) {
    if (key === 'importBundle') {
      actions.set(key, sections.get('transfer'));
    } else if (labels.has(key) && groups.has(key)) {
      actions.set(key, groups.get(key) + ' · ' + labels.get(key));
    }
  }
  return { sections, actions };
}
const hub = readNavigation();
const { STEP_COPY, ABOUT_SECTIONS, ABOUT_OMIT, aboutSectionLines } = await import(
  pathToFileURL(path.join(WEB, 'utils', 'tutorialCopy.ts')).href
);
const onb = await import(pathToFileURL(path.join(WEB, 'onboarding.ts')).href);

// R1 步骤 id 联合 = STEP_COPY 键集合(有 id 无文案 / 有文案无 id 都是红)
const unionSrc = read('onboarding.ts');
const m = unionSrc.match(/export type TutorialStepId =([\s\S]*?);/);
if (!m) {
  fail('R1', 'onboarding.ts 里找不到 `export type TutorialStepId = …;`(改了写法要同步本脚本)');
} else {
  const ids = [...m[1].matchAll(/'([a-z]-[a-z-]+)'/g)].map((x) => x[1]);
  const copyIds = Object.keys(STEP_COPY);
  const missing = ids.filter((id) => !copyIds.includes(id));
  const extra = copyIds.filter((id) => !ids.includes(id));
  if (missing.length) fail('R1', `步骤 id 有类型无文案: ${missing.join(', ')}`);
  if (extra.length) fail('R1', `文案有步骤 id 不在类型联合里: ${extra.join(', ')}`);
  if (!missing.length && !extra.length) info(`R1 步骤 id ↔ 文案 ${copyIds.length} 条一一对应`);
}

// R2 每个跳转落点必须可达,且 navLabel 等于真实标签
for (const [id, c] of Object.entries(STEP_COPY)) {
  if (!c.nav) continue;
  const label = c.navLabel ?? '';
  if (!label) {
    fail('R2', `${id} 有 nav 却没有 navLabel(浮条与步骤条要显示位置)`);
    continue;
  }
  if (c.nav.kind === 'section') {
    const real = hub.sections.get(c.nav.section);
    if (!real) {
      fail('R2', `${id} 指向分区 '${c.nav.section}',但综合设置导航里没有这个 section(已删/改名?)`);
    } else if (real !== label) {
      fail('R2', `${id} 的 navLabel「${label}」≠ 真实标题「${real}」`);
    }
  } else {
    const real = hub.actions.get(c.nav.panel);
    if (!real) {
      fail('R2', `${id} 指向面板 '${c.nav.panel}',但综合设置导航里没有这个 action(已删/改名?)`);
    } else if (label !== real) {
      fail('R2', `${id} 的 navLabel「${label}」里没有真实项名「${real}」`);
    }
  }
}

// R3 界面名词表:每个登记的界面名必须还在源码里(改名 = 红)
for (const n of UI_NOUNS) {
  let src;
  try {
    src = read(n.file);
  } catch {
    fail('R3', `名词表指向的文件不存在: web/src/${n.file}`);
    continue;
  }
  const hit = n.re ? new RegExp(n.re, 'm').test(src) : src.includes(n.term);
  if (!hit) {
    fail(
      'R3',
      `界面名「${n.term}」在 web/src/${n.file} 里已找不到${n.re ? '(按 re 匹配)' : ''}` +
        ` —— 教程引用的界面改名或被删了`,
    );
  }
}

// R4 退役叫法不得复现于标题与跳转标签
for (const [id, c] of Object.entries(STEP_COPY)) {
  for (const field of [c.title, c.navLabel ?? '', ...c.lines]) {
    for (const bad of RETIRED_LABELS) {
      if (field.includes(bad)) {
        fail('R4', `${id} 的标题/跳转标签写着退役名「${bad}」:「${field}」`);
      }
    }
  }
}
// R4b nav 目标不得指向已退役的 section key(类型上已不存在,这里防有人加回来)
for (const [id, c] of Object.entries(STEP_COPY)) {
  if (c.nav?.kind === 'section' && !hub.sections.has(c.nav.section)) {
    fail('R4b', `${id} 的 nav.section='${c.nav.section}' 不是当前设置分区键`);
  }
}

// R5 关于页速览覆盖:每个步骤要么进 ABOUT_SECTIONS,要么在 ABOUT_OMIT 里写明理由
{
  const covered = new Set(ABOUT_SECTIONS.flatMap((s) => s.steps));
  const omitted = new Map((ABOUT_OMIT ?? []).map((o) => [o.id, o.reason]));
  const allIds = Object.keys(STEP_COPY);
  for (const id of allIds) {
    if (covered.has(id)) continue;
    if (!omitted.has(id)) fail('R5', `步骤 ${id} 既不在关于页速览里,也没在 ABOUT_OMIT 写明理由`);
    else if (!omitted.get(id) || !omitted.get(id).trim()) fail('R5', `ABOUT_OMIT 的 ${id} 缺理由`);
  }
  for (const id of covered) {
    if (!allIds.includes(id)) fail('R5', `ABOUT_SECTIONS 引用了不存在的步骤 ${id}`);
  }
  // 速览正文不得为空(引用步骤后 lines 为空说明文案被删空)
  for (const s of ABOUT_SECTIONS) {
    if (aboutSectionLines(s).length === 0) fail('R5', `关于页段落「${s.heading}」一行正文都没有`);
  }
}

// R6 入门两步和可选指南共用五个跳转入口。
{
  const plan = onb.buildTutorialPlan();
  const extras = onb.OPTIONAL_TUTORIAL;
  const expected = ['r-card', 's-api', 'r-preset', 'r-memory', 's-sync'];
  if (plan.join() !== 'r-card,s-api' || extras.join() !== 'r-preset,r-memory,s-sync' ||
      Object.keys(STEP_COPY).length !== expected.length ||
      expected.some(id => !STEP_COPY[id]?.nav || !STEP_COPY[id]?.action) ||
      ABOUT_SECTIONS.flatMap(section => section.steps).join() !== [...plan, ...extras].join()) {
    fail('R6', '首启两步、进阶入口或关于页五个跳转落点不一致');
  } else info('R6 首启两步、可选指南和五个跳转落点已核对');
}

// R7 导航、教程与真实独立面板的开关必须一致。
{
  const modalsSrc = read('modals.ts');
  const flags = new Set([...modalsSrc.matchAll(/modal\('([A-Za-z]+)',/g)].map((x) => x[1]));
  if (flags.size === 0) fail('R7', 'modals.ts 里解析不到任何 modal(\'flag\', …) 声明(注册表写法变了?)');
  for (const [panel, flag] of Object.entries(onb.PANEL_STORE_FLAG)) {
    if (!flags.has(flag) || inline.INLINE_PANEL_FLAG[panel] !== flag || !hub.actions.has(panel)) {
      fail('R7', `panel '${panel}' 映射到开关 '${flag}',但弹窗注册表里没有这个 flag`);
    }
  }
  if (!fails.some((f) => f.startsWith('[R7]'))) info(`R7 panel 映射 ${Object.keys(onb.PANEL_STORE_FLAG).length} 条均命中 modals.ts flag`);
}

// ===== 输出 =====
if (VERBOSE) for (const i of infos) console.log(`  INFO ${i}`);
if (fails.length) {
  console.log('========== 新手教程防漂移机检 ==========');
  for (const f of fails) console.log(`  [FAIL] ${f}`);
  console.log(`\n[FAIL] ${fails.length} 处失配 —— 教程内容与真实界面已分叉,按上面提示改**代码侧**`);
  console.log('        (界面确实改了 → 改 utils/tutorialCopy.ts 的步骤表/名词表;`--verbose` 看步数现值)');
  process.exit(1);
}
console.log('[ OK ] 新手教程防漂移机检:步骤表/跳转落点/界面名词/退役名/速览覆盖/步数/panel 开关映射 七类一致');
if (!VERBOSE) console.log('        （`--verbose` 打印步数与逐条派生值）');
