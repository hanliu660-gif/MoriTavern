<script setup lang="ts">
import SceneIcon from './scene/SceneIcon.vue';
import { edition } from './scene/edition';
import { vDialogue } from './scene/dialogue';
import { clockLabel, illustrated } from './scene/reader';
// 单条消息渲染组件(前端性能优化·渲染缓存):
// 消息气泡模板与 assistant 渲染逻辑从 ChatWindow 迁入,渲染结果用 computed 按消息维度缓存,
// 依赖精确到 (消息 id/content/content_display/extra、正则脚本版本 hash、renderHtml 偏好);
// 流式 token 到达时仅当前生成中的消息重算,历史消息零重渲染。
// 注意:样式类名与 DOM 结构语义与迁入前完全一致(style.css 全局选择器依赖),不得随意改名。
import { computed, defineAsyncComponent, nextTick, onUnmounted, ref, watch } from 'vue';
import { useAppStore } from '../store';
import type { UiMessage } from '../sseReducer';
import type { RegexScript } from '../api';
import { hasStatusPlaceholderScript, buildMessageRenderText } from '../render';
import { messageHtmlCache, buildMessageRenderKey } from '../renderCache';
import { useUserPersona } from '../composables/useUserPersona';
import { useImageGenStore } from '../stores/imageGen';
import { stripInlineImageTagsForDisplay } from '../utils/imageTags';
import type { GeneratedImageSlot } from '../api/imageGen';
import { resolveMessageSpeaker } from '../utils/groupSpeaker';
import type { CharacterRenderTemplates } from '../utils/renderTemplates';
import { askConfirm, showToast } from '../composables/useFeedback';
import { useTtsPlayer } from '../composables/useTtsPlayer';
import {
  buildRenderSlotHtml,
  displayText,
  interrupted,
  messageImages,
  messagePlain,
  renderAssistantMessageHtml,
  renderReasoningDisplay,
  renderUserMessageHtml,
  statusBar,
  swipePosition,
  swipeTotal,
  truncated,
} from '../composables/useMessageItemRender';
const ThinkingBubble = defineAsyncComponent(() => import('./ThinkingBubble.vue'));
const MessageIllustCard = defineAsyncComponent(() => import('./image-gen/MessageIllustCard.vue'));

const { userName } = useUserPersona();
const userPortrait = computed(() => edition?.portraits?.[userName.value]);
const imgStore = useImageGenStore();
const speaker = computed(() => resolveMessageSpeaker(props.m.extra, props.characterName, props.avatarUrl));

const props = defineProps<{
  /** 消息对象(store 响应式;流式期间 content 被就地追加) */
  m: UiMessage;
  /** 是否处于编辑态(同一时刻仅一条,单编辑语义由父组件 editingId 保证) */
  editing: boolean;
  /** 头像来源(优先角色头像;无则父组件传 null,显示角色名首字) */
  avatarUrl: string | null;
  characterName: string;
  /** HTML 渲染开关(scoped HTML / 纯 markdown 分流) */
  renderHtml: boolean;
  /** 当前角色正则脚本(渲染依赖;引用替换或字段变化都会使 computed 失效) */
  scripts: RegexScript[];
  /** 消息楼层深度(0 = 最新一条):脚本 min_depth/max_depth 过滤依据;缺省按 0 处理
   *  (2026-10-06 FE-4:此前键取 `?? 0`、渲染传原始 undefined,两者过滤语义不同) */
  depth?: number;
  /** 正则脚本内容版本 hash:作为缓存失效兜底依赖(脚本变化时必变) */
  scriptHash: string;
  /** 当前角色卡脚本是否已授权(整页脚本卡改走隔离文档路径) */
  scriptAuthorized?: boolean;
  /** 超出前端渲染深度时延后重型 HTML/iframe 渲染 */
  deferHeavyHtml?: boolean;
  /** 角色卡 [RENDER:BEFORE] / [RENDER:AFTER] 展示层 EJS 界面模板 */
  renderTemplates?: CharacterRenderTemplates;
  /** 会话实时 MVU 变量修订号（最新楼层在变量更新后自动刷新 [RENDER:*] 界面） */
  mvuRev?: number;
}>();

const emit = defineEmits<{
  (e: 'start-edit', m: UiMessage): void;
  (e: 'save-edit', payload: { id: number; text: string; resend: boolean }): void;
  (e: 'cancel-edit'): void;
  /** 本条消息内容被自身 UI 动作改变(目前为 swipe 切换):父组件据此重跑脚本调度与滚动签名 */
  (e: 'mutated'): void;
}>();

const store = useAppStore();

/** 复制回执:每条消息独立;2s 后自动回到「复制」,不改变消息内容。 */
const copied = ref(false);
let copiedTimer: ReturnType<typeof setTimeout> | null = null;
/** 消息溢出菜单（收容「继续生成 / 从此分支 / 删除」，防与「编辑」紧贴误触） */
const moreOpen = ref(false);
function toggleMore(): void {
  moreOpen.value = !moreOpen.value;
}
function onMsgDocPointerDown(e: PointerEvent): void {
  if (!moreOpen.value) return;
  const target = e.target as Node | null;
  if (target && !rootEl.value?.contains(target)) moreOpen.value = false;
}
function onMsgDocKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape' && moreOpen.value) moreOpen.value = false;
}
if (typeof document !== 'undefined') {
  document.addEventListener('pointerdown', onMsgDocPointerDown);
  document.addEventListener('keydown', onMsgDocKeydown);
}
onUnmounted(() => {
  if (copiedTimer) clearTimeout(copiedTimer);
  if (typeof document !== 'undefined') {
    document.removeEventListener('pointerdown', onMsgDocPointerDown);
    document.removeEventListener('keydown', onMsgDocKeydown);
  }
});

async function copyMessage(text: string): Promise<void> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
    } else {
      const area = document.createElement('textarea');
      area.value = text;
      area.style.position = 'fixed';
      area.style.opacity = '0';
      document.body.appendChild(area);
      area.select();
      document.execCommand('copy');
      area.remove();
    }
    copied.value = true;
    if (copiedTimer) clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => { copied.value = false; }, 2000);
  } catch {
    // 剪贴板不可用时不做虚假成功回执;保留原文在消息里,用户可手动选择复制。
  }
}

/** 角色卡是否含渲染 HTML 状态栏的脚本(命中 <StatusPlaceHolderImpl/> 占位符) */
const hasStatusScript = computed(() => hasStatusPlaceholderScript(props.scripts));

/** 当前消息的图像(仅用户消息携带;独立于 html 渲染缓存) */
const userImages = computed(() => (props.m.role === 'user' ? messageImages(props.m) : []));

/**
 * 流式渲染节流(批次 G.1):
 *
 * 问题:后端逐 token 推送、sseReducer 逐 token 就地追加 `m.content`,若 `html` computed
 * 直接依赖 content,则每个 token 都对**整条增长中的消息**重跑 markdown + 重设 `v-html`,
 * 长回复呈 O(n²)(渲染成本随累计长度线性增长 × token 数)。
 *
 * 处置(不改数据层,内容仍逐 token 累积,不丢字):
 *   渲染**只读 `paintText`**,它是一份「按帧推进的文本快照」——
 *   - 非流式(streaming !== true):`paintText` 恒等于最新渲染文本,行为与节流前一致;
 *   - 流式中:content 变化只**记录**待绘文本并排期一帧(rAF 合帧),帧到达时统一推进
 *     `paintText`。一帧内到达的多个 token 因此只触发一次 markdown 重算。
 *
 * 关键取舍:必须让 computed **不直接依赖 content**——否则 Vue 的依赖追踪会因 content
 * 变化立即失效并重算,ref 节拍无法阻止(这正是初版 `void renderTick.value` 写法无效的原因)。
 * 故此处以「快照 + 按文本内容缓存」实现:computed 依赖 paintText(节拍变量),
 * 非流式时 paintText 与 content 同步,语义不变。
 *
 * rAF 在 node 测试环境不存在,退化用 16ms 定时器。
 */
/** 当前消息附带的生成插画槽位（extra.generated_images）与当前 swipe 索引 */
const generatedSlots = computed<GeneratedImageSlot[]>(() => {
  const raw = props.m.extra?.generated_images;
  return Array.isArray(raw) ? (raw as GeneratedImageSlot[]) : [];
});

const currentSwipeIdx = computed<number>(() => {
  const idx = props.m.extra?.swipe_id;
  return typeof idx === 'number' && Number.isInteger(idx) && idx >= 0 ? idx : 0;
});

function onIllustrateMessage(): void {
  const sid = store.currentSessionId;
  if (!sid || props.m.id <= 0) return;
  if (!imgStore.enabled) {
    showToast('请先在「生图工作台」开启并配置生图引擎', 'info');
    store.openSettingsAt('imageGen');
    return;
  }
  void imgStore.generateForMessage({
    sessionId: sid,
    messageId: props.m.id,
    swipeIndex: currentSwipeIdx.value,
  });
}

const renderTextSource = computed(() => {
  void props.scriptHash; // 脚本版本变化时强制重算依赖链
  const raw = buildMessageRenderText(
    displayText(props.m),
    statusBar(props.m),
    hasStatusScript.value,
  );
  if (imgStore.enabled && imgStore.config) {
    return stripInlineImageTagsForDisplay(raw, imgStore.config.tag_rules);
  }
  return raw;
});

/** 实际参与渲染的文本:非流式直通;流式按帧推进(见上方说明) */
const paintText = ref('');

// 可变状态须全部声明在下方 immediate watch **之前**:immediate 会立即执行回调,
// 若用 let 声明在 watch 之后会命中 TDZ(ReferenceError)。
let pendingText: string | null = null;
/** 待执行的绘制句柄:rAF 与 setTimeout 返回类型不同,但此处置为同一数值槽位,
 *  两种环境互不混用(分支内独立赋值/取消),无需断言。 */
let paintHandle: number | null = null;

function paint(): void {
  paintHandle = null;
  if (pendingText !== null) {
    paintText.value = pendingText;
    pendingText = null;
  }
}

/** 排期一次绘制(同帧内重复调用被合并;rAF 缺失时退化 16ms 定时器) */
function schedulePaint(): void {
  if (paintHandle !== null) return;
  if (typeof requestAnimationFrame === 'function') {
    paintHandle = requestAnimationFrame(paint);
  } else {
    paintHandle = window.setTimeout(paint, 16);
  }
}

function cancelScheduledPaint(): void {
  if (paintHandle !== null) {
    if (typeof cancelAnimationFrame === 'function') cancelAnimationFrame(paintHandle);
    else clearTimeout(paintHandle);
    paintHandle = null;
  }
  pendingText = null;
}

watch(
  renderTextSource,
  (next) => {
    if (!props.m.streaming) {
      cancelScheduledPaint();
      paintText.value = next; // 非流式:立即同步并取消挂起帧,防终态被旧帧回滚
      return;
    }
    pendingText = next;
    schedulePaint();
  },
  { immediate: true },
);

watch(
  () => props.m.streaming,
  (streaming) => {
    if (!streaming) {
      cancelScheduledPaint();
      paintText.value = renderTextSource.value;
    }
  },
);

onUnmounted(() => {
  cancelScheduledPaint();
});

/**
 * assistant 消息渲染(缓存于 computed,键见下):
 *  - HTML 与脚本分别授权。关闭 HTML 后只渲染普通正文。
 *  - 消息中的整页卡片和整页正则模板未授权时只预览静态内容。远程界面也要求脚本授权。
 *  - HTML 渲染开启:脚本命中走 scoped HTML(样式作用域化 + 脚本受控执行);
 *    脚本未命中走 HTML 子集路径(酒馆式:白名单放行结构标签,剥样式/事件,见 renderMessageHtml)。
 *  - HTML 渲染关闭:先剥隐藏占位符(<StatusPlaceHolderImpl/> 等),再 markdown。
 *
 * 缓存键(被读取即成为依赖):**paintText**(按帧推进的渲染文本快照,见上方节流说明;
 * 非流式时它同步跟随 content/content_display/extra.status_bar)、
 * props.scripts(渲染时逐字段读取)、props.scriptHash(版本兜底)、props.renderHtml。
 * swipe 切换由 store 改写 content(新对象)→ renderTextSource 变化 → 同步进 paintText
 * (非流式)或下一帧进(流式),渲染随之更新。
 */
const html = computed<string>(() => {
  void props.scriptHash; // 脚本版本变化时强制重算(即便 scripts 引用与字段未触发)
  // 渲染只读按帧推进的 paintText(不直接依赖 m.content):见上方节流说明
  const text = paintText.value;
  const scopeId = `m${props.m.id}`;
  // depth 一处归一化,缓存键与渲染同源:此前键取 `?? 0`、渲染传原始 undefined,
  // 而两者对脚本 min_depth/max_depth 的过滤语义不同(undefined=不过滤),
  // 键与渲染输入不等价(同一键可能命中不同渲染结果)
  const depth = props.depth ?? 0;
  // 流式中的每一帧都是「前缀」:逐帧入缓存会以每帧一条的速度把 500 容量全换成
  // 该消息的历史前缀(流式期间每帧一个新的键),稳定历史条目被挤光、P-9 缓存
  // 在生成时段完全失效;终态帧(m.streaming=false)才入缓存。
  // 流式帧本就不查表,提前返回可免去每帧构造超长键与 Map 查找。
  if (props.m.streaming) return renderMessageHtml(text, scopeId, depth);
  // 模块级缓存(2026-09-17 P-9):虚拟滚动卸载重挂时组件内 computed 缓存随之销毁,
  // 同一条消息来回滚动会反复重付 markdown / scoped 脚本 / sanitize 成本,故提到模块级。
  const effectiveHtml = props.renderHtml && !props.deferHeavyHtml;
  const key = buildMessageRenderKey({
    text,
    renderHtml: effectiveHtml,
    scriptHash: props.scriptHash,
    depth,
    scopeId,
    charName: store.currentCharacterName,
    userName: userName.value,
    framePages: Boolean(props.scriptAuthorized) && !props.deferHeavyHtml,
  });
  const cached = messageHtmlCache.get(key);
  if (cached !== undefined) return cached;
  const result = renderMessageHtml(text, scopeId, depth);
  messageHtmlCache.set(key, result);
  return result;
});

function renderMessageHtml(text: string, scopeId: string, depth: number): string {
  return renderAssistantMessageHtml({
    m: props.m,
    text,
    scopeId,
    depth,
    scripts: props.scripts,
    renderHtml: props.renderHtml,
    scriptAuthorized: props.scriptAuthorized,
    deferHeavyHtml: props.deferHeavyHtml,
    charName: store.currentCharacterName,
    userName: userName.value,
  });
}

const renderBeforeHtml = computed<string>(() => {
  void props.mvuRev;
  return buildRenderSlotHtml({
    m: props.m,
    entries: props.renderTemplates?.before,
    slot: 'before',
    renderHtml: props.renderHtml,
    scriptAuthorized: props.scriptAuthorized,
    deferHeavyHtml: props.deferHeavyHtml,
    depth: props.depth,
    mvuRev: props.mvuRev,
  });
});

const renderAfterHtml = computed<string>(() => {
  void props.mvuRev;
  return buildRenderSlotHtml({
    m: props.m,
    entries: props.renderTemplates?.after,
    slot: 'after',
    renderHtml: props.renderHtml,
    scriptAuthorized: props.scriptAuthorized,
    deferHeavyHtml: props.deferHeavyHtml,
    depth: props.depth,
    mvuRev: props.mvuRev,
  });
});

/** 状态栏是否以纯文本气泡展示:HTML 渲染开启且角色卡有状态栏脚本时,
 *  状态栏已由 HTML 卡片承载,隐藏纯文本气泡避免重复。 */
const statusBarVisible = computed<boolean>(() => {
  if (!statusBar(props.m)) return false;
  if (props.renderHtml && !props.deferHeavyHtml && hasStatusScript.value) return false;
  return true;
});

/**
 * 用户消息的 markdown HTML(UIVIS-2/UI-A3)。
 *
 * 改前:用户气泡用 `{{ }}` 插值,同一会话里「用户写 `- 第一条` 是字面文本、助手写同样的
 * 是 `<ul><li>`」——两种排版并存,读起来像回复坏了。现改与助手同走 markdown,
 * 但按用户输入的语义差异收窄两处(见 `renderUserMarkdown` 注释):关 linkify、不剥协议块。
 *
 * 安全基线不变:html:false 使原始标签一律转义,故**不需要**再过 sanitizeHtml 白名单
 * (免掉一次 sanitiser 成本,也不会误伤用户粘贴的代码片段)。
 *
 * 缓存复用 `messageHtmlCache`:键里 renderHtml 位在本路径恒为 false、scriptHash 位传固定
 * 标记 `user-md`,因此用户条目不会被助手条目命中(两条路径的渲染器不同,键必须可分)。
 */
const userHtml = computed<string>(() => {
  void props.scriptHash; // 脚本版本变化时同样强制重算(placement=1 正则脚本也作用于用户消息)
  const text = paintText.value;
  const scopeId = `m${props.m.id}`;
  const depth = props.depth ?? 0;
  const effectiveHtml = props.renderHtml && !props.deferHeavyHtml;
  const key = buildMessageRenderKey({
    text,
    renderHtml: effectiveHtml,
    scriptHash: `user-md:${props.scriptHash}`,
    depth,
    scopeId,
    charName: store.currentCharacterName,
    userName: userName.value,
    framePages: Boolean(props.scriptAuthorized) && !props.deferHeavyHtml,
  });
  const cached = messageHtmlCache.get(key);
  if (cached !== undefined) return cached;
  const result = renderUserMessageHtml({
    m: props.m,
    text,
    depth,
    scripts: props.scripts,
    renderHtml: props.renderHtml,
    scriptAuthorized: props.scriptAuthorized,
    deferHeavyHtml: props.deferHeavyHtml,
    charName: store.currentCharacterName,
    userName: userName.value,
  });
  if (!props.m.streaming) messageHtmlCache.set(key, result);
  return result;
});

// ===== 编辑态(文本本地管理,击键不触发父组件重渲染;保存时经事件上抛) =====
const editText = ref('');

/** 编辑框高度下限(与 shell.css .sv-edit-box textarea 的 min-height 对齐) */
const EDIT_BOX_MIN_HEIGHT = 110;

/**
 * 编辑框自适应高度:按内容撑高(下限 110px、上限视口 60%,超出后内部滚动)。
 * 固定 rows 的小窗只能看到长消息一角,滚动态易被误认为「内容缺失」;此处
 * 进入编辑态与击键时重算,resize: vertical 保留供手动拖拽覆盖。
 * 高度按 border-box 计(全局 * 规则),需补上边框厚,否则恒差几像素出滚动条。
 */
function autosizeEditBox(el: EventTarget | null): void {
  if (typeof HTMLTextAreaElement === 'undefined' || !(el instanceof HTMLTextAreaElement)) return;
  el.style.height = 'auto';
  const max = Math.round(window.innerHeight * 0.6);
  const borders = el.offsetHeight - el.clientHeight;
  el.style.height = `${Math.min(Math.max(el.scrollHeight + borders, EDIT_BOX_MIN_HEIGHT), max)}px`;
}

watch(
  () => props.editing,
  async (on) => {
    editText.value = on ? props.m.content : '';
    if (!on) return;
    // 文本写入 DOM 后再量内容高度(覆盖虚拟滚动重挂时 editing 已为 true 的场景)
    await nextTick();
    autosizeEditBox(rootEl.value?.querySelector('textarea') ?? null);
  },
  { immediate: true },
);

/** swipe 版本切换:store 替换消息对象(新引用),渲染缓存自动失效;
 *  完成后通知父组件重跑脚本调度(中部消息变更不在 O(1) 签名内)。 */
async function onSwipe(target: number): Promise<void> {
  await store.swipeMessage(props.m.id, target);
  emit('mutated');
}

const { ttsEnabled, playingMessageId: ttsPlayingId, loadingMessageId: ttsLoadingId, toggleSpeakMessage } = useTtsPlayer();
const onSpeakMessage = (): void => { void toggleSpeakMessage(props.m.id, props.m.content, speaker.value.name || store.currentCharacterName || undefined); };

/** 存在更早的 user 消息时才允许「生成新版本」(开场白无前序用户消息,重生成必然无输入) */
const canRegenerate = computed<boolean>(() => {
  const list = store.messages;
  const idx = list.findIndex((x) => x.id === props.m.id);
  if (idx < 0) return true; // 独立挂载/单测场景未入列表时保留默认可见
  for (let i = idx - 1; i >= 0; i--) {
    if (list[i].role === 'user') return true;
  }
  return false;
});

/** 末条已落库 assistant 允许「继续生成」 */
const canContinue = computed<boolean>(() => {
  if (props.m.role !== 'assistant' || props.m.id <= 0) return false;
  const list = store.messages;
  return list.length > 0 && list[list.length - 1]?.id === props.m.id;
});

/** 截断/中断提示条数据(合并同构模板以保持轻量) */
const truncNotice = computed<{ tag: string; text: string } | null>(() => {
  if (truncated(props.m)) {
    return { tag: '截断', text: '回复已达到长度上限。点「接着写」继续，或在「模型与回复」的「回复设置」调高回复上限。' };
  }
  if (interrupted(props.m)) {
    return { tag: '已中断', text: '已停止。可以接着写，也可以再生成一版。' };
  }
  return null;
});

/** 任意已落库消息均支持从该楼层创建分支会话 */
const canFork = computed<boolean>(() => props.m.id > 0 && !props.m.streaming);

/** 计算本楼之后会被丢弃的后续楼层数(中楼重发/重生成防误删) */
function followingCount(): number {
  const list = store.messages;
  const idx = list.findIndex((x) => x.id === props.m.id);
  return idx >= 0 ? Math.max(0, list.length - 1 - idx) : 0;
}

async function runWithToast(label: string, fn: () => Promise<void>): Promise<void> {
  try {
    await fn();
  } catch (e) {
    showToast(`${label}失败：${(e as Error).message}`, 'error');
  }
}

async function confirmAndRun(title: string, message: string, confirmText: string, fn: () => Promise<void>): Promise<void> {
  if (!(await askConfirm({ title, message, confirmText, danger: true }))) return;
  await runWithToast(title, fn);
}

async function onResend(edited = false): Promise<void> {
  const count = followingCount();
  const session = store.currentSessionId;
  const id = props.m.id;
  const text = editText.value;
  if (count > 0 && !(await askConfirm({
    title: edited ? '在分支保存并重发' : '在分支重发',
    message: `这条消息后还有 ${count} 条消息。将在新分支中继续，原会话和后文都保留，可从会话列表切回。`,
    confirmText: '在分支重发',
  }))) return;
  if (store.currentSessionId !== session || props.m.id !== id || store.generating) return;
  if (edited) emit('save-edit', { id, text, resend: true });
  else await runWithToast('重发消息', () => store.resendMessage(id));
}

async function onRegenerate(): Promise<void> {
  const drop = followingCount();
  if (drop > 0) return confirmAndRun('生成新版本', `从此楼重新生成将丢弃之后的 ${drop} 条消息，确定继续？`, '生成新版本', () => store.regenerateMessage(props.m.id));
  await runWithToast('生成新版本', () => store.regenerateMessage(props.m.id));
}

const onRemove = (): Promise<void> => confirmAndRun('删除消息', '确定删除这条消息吗？删除后无法撤销。', '删除', () => store.removeMessage(props.m.id));

async function onContinue(): Promise<void> {
  try { await store.continueMessage(props.m.id); } catch (e) { showToast(`继续生成失败：${(e as Error).message}`, 'error'); }
}

async function onFork(): Promise<void> {
  try {
    const forked = await store.forkFromMessage(props.m.id);
    if (forked) showToast(`已创建分支「${forked.title}」并切换`, 'success');
  } catch (e) {
    showToast(`创建分支失败：${(e as Error).message}`, 'error');
  }
}

/** 思考过程文本:流式期优先取临时 reasoning,历史回填取落库 extra.thinking(不参与正文 HTML 缓存键) */
const thinkingText = computed<string>(() => {
  if (typeof props.m.reasoning === 'string' && props.m.reasoning.trim()) {
    return props.m.reasoning.trim();
  }
  const persisted = props.m.extra?.thinking;
  return typeof persisted === 'string' ? persisted.trim() : '';
});

/** 思考过程展示（应用 ST placement=6 展示正则；无命中沿用纯文本 <pre>） */
const thinkingDisplay = computed(() => {
  void props.scriptHash;
  const raw = thinkingText.value;
  if (!raw) return null;
  return renderReasoningDisplay({
    text: raw,
    scopeId: `m${props.m.id}`,
    depth: props.depth ?? 0,
    scripts: props.scripts,
    renderHtml: props.renderHtml && !props.deferHeavyHtml,
    charName: store.currentCharacterName,
    userName: userName.value,
  });
});

/** 三分支各自的根元素(v-if 同时仅一个挂载),供虚拟滚动观察器定位 */
const rootEl = ref<HTMLElement | null>(null);
defineExpose({ rootEl });
</script>

<template>
  <!-- 用户消息 -->
  <div v-if="m.role === 'user'" ref="rootEl" class="sv-msg user mes" is_user="true" :class="{ 'sv-msg-enter': (depth ?? 0) === 0 }" :data-kd-msg-id="m.id" :data-kd-vm-id="m.id">
    <!-- 编辑态 -->
    <div v-if="editing" class="sv-edit-box">
      <div class="sv-edit-label">编辑用户消息</div>
      <textarea v-model="editText" rows="5" @input="autosizeEditBox($event.target)"></textarea>
      <div class="sv-edit-actions">
        <button class="sv-btn ghost sv-btn-sm" @click="emit('cancel-edit')">取消</button>
        <button class="sv-btn ghost sv-btn-sm" @click="emit('save-edit', { id: m.id, text: editText, resend: false })">只改文字</button>
        <button
          class="sv-btn primary sv-btn-sm"
          title="有后续消息时，在新分支保存修改并重新生成"
          :disabled="store.generating || !editText.trim()"
          @click="onResend(true)"
        >
          {{ followingCount() ? '保存并从这里分支重发' : '保存并重发' }}
        </button>
      </div>
    </div>
    <!-- 展示态 -->
    <template v-else>
      <template v-if="illustrated">
        <span class="sv-avatar sv-scene-user" aria-hidden="true">
          <img v-if="userPortrait" :src="userPortrait" alt="" />
          <template v-else>{{ (userName || '我').charAt(0) }}</template>
        </span>
        <div class="sv-msg-name">{{ userName || '你' }} <small>我</small><time v-if="m.created_at" :datetime="m.created_at">{{ clockLabel(m.created_at) }}</time></div>
      </template>
      <div v-else class="sv-msg-name">你</div>
      <!-- UIVIS-2/UI-A3:用户正文改走 markdown(与助手同一排版语言)。
           html:false 保证原始标签转义,故可直接 v-html,不经 sanitizeHtml 白名单。
           图像附件仍留在气泡内、文本之后(不能与 v-html 同元素,故文本单独一层)。 -->
      <div class="mes_text sv-msg-bubble sv-msg-md sv-chat-reply" :class="{ 'sv-stream-cursor': m.streaming }">
        <div v-dialogue="illustrated" v-html="userHtml" />
        <!-- 图像附件(视觉能力包 D2):extra.image_refs 只存引用,渲染走 /api/images(免 Bearer)。
             放在气泡内、文本之后;模板层渲染,不进 v-html 渲染缓存(缓存键不含 extra)。 -->
        <div v-if="userImages.length" class="sv-msg-images">
          <a
            v-for="img in userImages"
            :key="img.id"
            :href="`/api/images/${img.id}`"
            target="_blank"
            rel="noopener"
            :title="img.name"
          >
            <img :src="`/api/images/${img.id}`" :alt="img.name" loading="lazy" />
          </a>
        </div>
      </div>
      <div v-if="!m.streaming" class="sv-msg-actions">
        <button class="sv-msg-action" :title="copied ? '已复制' : '复制'" @click="copyMessage(displayText(m))"><SceneIcon v-if="illustrated" :name="copied ? 'check-check' : 'copy'" :size="15" /><span :class="{ 'sr-only': illustrated }">{{ copied ? '已复制' : '复制' }}</span></button>
        <button class="sv-msg-action" :disabled="store.generating" title="编辑" @click="emit('start-edit', m)"><SceneIcon v-if="illustrated" name="pencil" :size="15" /><span :class="{ 'sr-only': illustrated }">编辑</span></button>
        <button class="sv-msg-action" :disabled="store.generating" title="有后续消息时，在新分支重新生成" @click="onResend()">
          <SceneIcon v-if="illustrated" name="git-branch" :size="15" /><span :class="{ 'sr-only': illustrated }">{{ followingCount() ? '从这里分支重发' : '重发' }}</span>
        </button>
        <span class="sv-msg-more-wrap">
          <button
            type="button"
            class="sv-msg-action sv-msg-more-btn"
            :aria-expanded="moreOpen"
            aria-haspopup="menu"
            title="更多操作（分支 / 删除）"
            @click.stop="toggleMore"
          >⋯</button>
          <Transition name="sv-pop"><div v-if="moreOpen" class="sv-msg-more-menu" role="menu">
            <button
              v-if="canFork"
              type="button"
              class="sv-msg-more-item"
              role="menuitem"
              :disabled="store.generating"
              @click="moreOpen = false; onFork()"
            >从此分支</button>
            <button
              type="button"
              class="sv-msg-more-item sv-msg-more-danger"
              role="menuitem"
              :disabled="store.generating"
              @click="moreOpen = false; onRemove()"
            >删除</button>
          </div></Transition>
        </span>
      </div>
    </template>
  </div>

  <!-- assistant 消息 -->
  <div v-else-if="m.role === 'assistant'" ref="rootEl" class="sv-msg assistant mes" is_user="false" :class="{ 'sv-msg-enter': (depth ?? 0) === 0 }" :data-kd-msg-id="m.id" :data-kd-vm-id="m.id">
    <span class="sv-avatar char">
      <img v-if="speaker.avatarUrl" :src="speaker.avatarUrl" alt="" />
      <template v-else>{{ speaker.name.charAt(0) }}</template>
    </span>
    <div class="min-w-0">
      <div class="sv-msg-name">{{ speaker.name }}<time v-if="illustrated && m.created_at" :datetime="m.created_at">{{ clockLabel(m.created_at) }}</time></div>

      <!-- 编辑态 -->
      <div v-if="editing" class="sv-edit-box">
        <div class="sv-edit-label">编辑消息 · {{ speaker.name }}</div>
        <textarea v-model="editText" rows="6" @input="autosizeEditBox($event.target)"></textarea>
        <div class="sv-edit-actions">
          <button class="sv-btn ghost sv-btn-sm" @click="emit('cancel-edit')">取消</button>
          <button class="sv-btn primary sv-btn-sm" @click="emit('save-edit', { id: m.id, text: editText, resend: false })">只改文字</button>
        </div>
      </div>

      <!-- 展示态 -->
      <template v-else>
        <ThinkingBubble
          v-if="thinkingDisplay && (thinkingDisplay.text.trim() || thinkingDisplay.html)"
          :text="thinkingDisplay.text"
          :html="thinkingDisplay.html"
          :streaming="Boolean(m.streaming)"
          :has-content="Boolean(displayText(m).trim())"
        />
        <div
          v-if="renderBeforeHtml"
          class="sv-render-slot sv-render-slot-before"
          v-html="renderBeforeHtml"
        ></div>
        <div
          v-if="!m.streaming || displayText(m).length > 0 || !thinkingText"
          v-dialogue="illustrated && !renderHtml"
          class="sv-msg-bubble sv-msg-md mes_text"
          :class="{
            'sv-stream-cursor': m.streaming,
            'sv-chat-prose': !renderHtml,
            'sv-msg-html': renderHtml,
          }"
          v-html="html"
        ></div>
        <div
          v-if="renderAfterHtml"
          class="sv-render-slot sv-render-slot-after"
          v-html="renderAfterHtml"
        ></div>
        <!-- 截断提示(可观测性问题①,2026-09-15):上游 finish_reason=length 表示
             触达 max_tokens、正文被腰斩。任务模式的调用情况面板早有「截断」徽标,
             聊天此前完全静默,用户会把半截回复当完整内容。标记取自 extra.truncated
             (finish 事件即时写入 + 后端落库,刷新后仍在)。 -->
        <div v-if="truncNotice" class="sv-trunc-note">
          <span class="sv-badge trunc">{{ truncNotice.tag }}</span>
          <span class="sv-trunc-text">{{ truncNotice.text }}</span>
          <button
            v-if="canContinue && !store.generating"
            type="button"
            class="sv-btn primary sv-btn-sm sv-trunc-act"
            @click="onContinue"
          >接着写</button>
        </div>
        <div v-if="statusBarVisible" class="sv-status-bar">{{ statusBar(m) }}</div>
        <MessageIllustCard
          v-if="m.id > 0 && store.currentSessionId && (generatedSlots.length > 0 || imgStore.jobsForMessage(m.id).length > 0)"
          :session-id="store.currentSessionId"
          :message-id="m.id"
          :slots="generatedSlots"
          :swipe-index="currentSwipeIdx"
        />
        <div v-if="!m.streaming" class="sv-msg-actions">
          <!-- 阶段六 6f:多版本切换(◀ n/N ▶)+ 生成新版本;单版本不显示切换 -->
          <template v-if="swipeTotal(m) > 1">
            <button
              class="sv-swipe-btn"
              :disabled="swipePosition(m) <= 1"
              title="上一个版本"
              @click="onSwipe(swipePosition(m) - 2)"
            >◀</button>
            <span class="sv-swipe-count">{{ swipePosition(m) }}/{{ swipeTotal(m) }}</span>
            <button
              class="sv-swipe-btn"
              :disabled="swipePosition(m) >= swipeTotal(m)"
              title="下一个版本"
              @click="onSwipe(swipePosition(m))"
            >▶</button>
          </template>
          <button class="sv-msg-action" :title="copied ? '已复制' : '复制'" @click="copyMessage(displayText(m))"><SceneIcon v-if="illustrated" :name="copied ? 'check-check' : 'copy'" :size="15" /><span :class="{ 'sr-only': illustrated }">{{ copied ? '已复制' : '复制' }}</span></button>
          <button
            v-if="m.id > 0"
            type="button"
            class="sv-msg-action"
            :disabled="store.generating"
            title="为本条剧情生成插画配图"
            @click="onIllustrateMessage"
          ><SceneIcon v-if="illustrated" name="image" :size="15" /><span :class="{ 'sr-only': illustrated }">配图</span></button>
          <button v-if="ttsEnabled && !m.streaming && m.id > 0" class="sv-msg-action" :disabled="store.generating" @click="onSpeakMessage">{{ ttsLoadingId === m.id ? '合成中…' : (ttsPlayingId === m.id ? '⏹ 停止' : '朗读') }}</button>
          <button
            v-if="canRegenerate"
            class="sv-msg-action"
            :disabled="store.generating"
            title="生成另一版回复。有后文时需先确认删除后续消息"
            @click="onRegenerate"
          ><SceneIcon v-if="illustrated" name="rotate-ccw" :size="15" /><span :class="{ 'sr-only': illustrated }">{{ followingCount() ? '删除后文并重新生成' : '再生成一版' }}</span></button>
          <button class="sv-msg-action" :disabled="store.generating" title="编辑" @click="emit('start-edit', m)"><SceneIcon v-if="illustrated" name="pencil" :size="15" /><span :class="{ 'sr-only': illustrated }">编辑</span></button>
          <span class="sv-msg-more-wrap">
            <button
              type="button"
              class="sv-msg-action sv-msg-more-btn"
              :aria-expanded="moreOpen"
              aria-haspopup="menu"
              title="更多操作（继续生成 / 分支 / 删除）"
              @click.stop="toggleMore"
            >⋯</button>
            <Transition name="sv-pop"><div v-if="moreOpen" class="sv-msg-more-menu" role="menu">
              <button
                v-if="canContinue"
                type="button"
                class="sv-msg-more-item"
                role="menuitem"
                :disabled="store.generating"
                @click="moreOpen = false; onContinue()"
              >接着写</button>
              <button
                v-if="canFork"
                type="button"
                class="sv-msg-more-item"
                role="menuitem"
                :disabled="store.generating"
                @click="moreOpen = false; onFork()"
              >从此分支</button>
              <button
                type="button"
                class="sv-msg-more-item sv-msg-more-danger"
                role="menuitem"
                :disabled="store.generating"
                @click="moreOpen = false; onRemove()"
              >删除</button>
            </div></Transition>
          </span>
        </div>
      </template>
    </div>
  </div>

  <!-- system 消息 -->
  <div v-else ref="rootEl" class="sv-msg system" :data-kd-msg-id="m.id" :data-kd-vm-id="m.id">
    <div class="sv-msg-bubble">{{ messagePlain(displayText(m)) }}</div>
  </div>
</template>

<style scoped src="./ChatMessageItem.css"></style>
