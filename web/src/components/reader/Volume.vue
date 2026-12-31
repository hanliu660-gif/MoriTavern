<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, provide, ref, shallowRef, toRef, watch } from 'vue';
import { attachReaderTheme } from '../../extensions/presentation/theme';
import { useChatTopbarController } from '../chat/useChatTopbarController';
import { useChatInputController } from '../chat/useChatInputController';
import { askConfirm, showToast } from '../../composables/useFeedback';
import { READER_REPLIES } from '../../composables/readerReplies';
import { useDialogFocus } from '../../composables/useDialogFocus';
import { useImageGenStore } from '../../stores/imageGen';
import { useChatImageGen } from '../../composables/useChatImageGen';
import { activeScriptPanel, closeScriptPanel } from '../../composables/useGlobalTavernScripts';
import { LocalImportError } from '../../utils/transferFiles';
import type { SlashExecResult } from '../../utils/tavernRuntimeTypes';
import { activateScriptShortcut, type ScriptShortcut } from '../../composables/scriptShortcuts';
import { provideReaderScriptPanels } from './useReaderScriptPanels';
import CardScriptButtonsBar from '../CardScriptButtonsBar.vue';
import ScriptPanelIcon from '../ScriptPanelIcon.vue';
import { safeModeActive } from '../../composables/useSafeMode';
import { useCanvasBounds } from './readerInteraction';
import { swipePosition } from '../../composables/messageMetadata';
import { openQuickBarManager } from '../../utils/quickBar';
import { prefersReducedMotion, toggleDarkMode } from '../../theme';
import { edition } from '../scene/edition';
import { clockLabel } from '../scene/reader';
import { useVolume, portrait } from './library';
import { fitDraft, observeDraftWidth, observeSafeArea, shell } from './frame';
import { menuActions, quickLabel, type MenuAction } from './menu';
import Duskorbit from './Duskorbit.vue';
import { inTauri, isAndroid, isAndroidTauri } from '../../platform';
import Logo from './Logo.vue';
import Library from './Library.vue';
import Bindings from './Bindings.vue';
import Pages from './Pages.vue';
import { useReaderLayers } from './useReaderLayers';
import ReaderSection from './ReaderSection.vue';
import ReaderRows from './ReaderRows.vue';
import { canRegenerate, sceneFor, waitingForAuthorization } from './reading';
import GroupChatBar from '../GroupChatBar.vue';
import { useReaderTool } from './readerTool';
import ReaderText from './ReaderText.vue';
import MessageExtras from './MessageExtras.vue';
import Icon from './Icon.vue';
import iconSymbols from './original/icons.svg?raw';
import Face from './Face.vue';

const AuthorNote = defineAsyncComponent(() => import('../AuthorNoteModal.vue'));
const Inspector = defineAsyncComponent(() => import('../PromptInspectorModal.vue'));
const emit = defineEmits<{ frameReady: [] }>();
const chat = useChatTopbarController();
const { currentSessionId, currentCharacterName, activeMaskBadge, currentGreetings, authorNoteOpen, promptInspectorOpen } = chat;
const props = defineProps<{ restoring?: boolean }>();
const { panels, hasCardScripts, pendingMvu } = provideReaderScriptPanels();
const input = useChatInputController(() => panels.value, {
  autoGrow: false, restoring: () => props.restoring, startSlash,
});
const { store, text, textareaRef, fileInput, attachments, generating, sending, stopping, quickBar, model,
  scriptShortcuts, composing, slashMenuOpen, slashReply, slashFiltered, slashIndex, draftStorageFailed } = input;
const replyBlocked = computed(() => !store.currentCharacterId || store.chatUnavailable ||
  (input.quickAutoSend.value && (store.generating || sending.value)));
provide(READER_REPLIES, {
  blocked: replyBlocked,
  use(reply) {
    if (replyBlocked.value) return;
    const saved = input.enabledQuickReplies.value.find(row => row.id === reply.id);
    if (!saved || saved.content !== reply.content) {
      showToast('这条回复已经变更，请重新选择。', 'info');
      return;
    }
    if (!store.requestSettingsClose()) return;
    close();
    input.fillQuickReply(saved);
    if (!input.quickAutoSend.value) void nextTick(() => textareaRef.value?.focus());
  },
});
if (!store.promptInject) void store.loadPromptInject();
const images = useImageGenStore();
useChatImageGen(generating, currentSessionId, toRef(store, 'messages'));
const book = useVolume();
const { stage, stream, settings, phone, skin, active } = book;
// 跟随 stage 容器查询。窄屏的桌面侧栏没有布局，不为它排序角色与会话。
// 一旦展开过就保留实例，旋转、折叠再展开时仍能回到原来的列表位置。
const sidebar = shallowRef<HTMLElement>();
const sidebarReady = ref(typeof ResizeObserver === 'undefined');
watch(sidebar, (el, _, onCleanup) => {
  if (!el || sidebarReady.value) return;
  const observer = new ResizeObserver(([entry]) => {
    if (!entry || entry.contentRect.width <= 0) return;
    sidebarReady.value = true;
    observer.disconnect();
  });
  observer.observe(el);
  onCleanup(() => observer.disconnect());
});
const ready = shallowRef<HTMLIFrameElement>();
const attach = ref<HTMLInputElement>();
const importing = ref(false);
const importNotice = ref('');
const stack = ref<string[]>([]);
const sectionOpen = computed(() => store.settingsOpen || store.readerSettingsSuspended);
const { covered, obscured, turn, push, previousQuery, restoredSessions } = useReaderLayers(stage, stack, sectionOpen);
const page = computed(() => stack.value.at(-1) ?? '');
// 收起时保留确认监听和本次决定。上层表单退出后再显示，不打断正在编辑的内容。
const traceFromMenu = ref(false);
watch(() => store.agentPanelOpen, open => { if (!open) traceFromMenu.value = false; });
const tracing = computed(() => store.agentPanelOpen && (!page.value || traceFromMenu.value) && !covered.value &&
  !sectionOpen.value && !activeScriptPanel.value);
const pendingAuthorization = computed(() => waitingForAuthorization(store.agent.toolCalls, currentSessionId.value));
const { component: AgentPanel, failed: traceFailed, load: loadTrace } =
  useReaderTool(() => import('../AgentPanel.vue'));
// AgentPanel 在首次挂载时也会检查待确认请求。加载失败仍给出重试入口，不跨会话打开。
watch(() => store.agentPanelOpen || pendingAuthorization.value, wanted => {
  if (wanted) void loadTrace();
}, { immediate: true });
watch(traceFailed, failed => {
  if (failed && pendingAuthorization.value) store.openToolAuthorization();
});
const tracePane = ref<HTMLElement | null>(null);
const traceOverlay = tracing;
useDialogFocus(computed(() => traceOverlay.value ? tracePane.value : null), () => store.collapseAgentPanel());
watch([traceOverlay, AgentPanel], ([open]) => {
  // 进入排查页后，焦点从当前标签开始。
  if (open) tracePane.value?.querySelector<HTMLElement>('[data-check][aria-pressed="true"],[data-reader-trace-close]')?.focus();
}, { flush: 'post' });
const actionId = ref(0);
const editing = ref(0);
const rewrite = ref('');
const nextMessage = ref(false);
const char = computed(() => store.currentCharacter);
const firstCard = computed(() => !char.value ||
  (char.value.id === 'builtin-system' && store.characters.every(card => card.id === 'builtin-system')));
watch(() => store.currentCharacterId, () => { importNotice.value = ''; });
const avatar = computed(() => portrait(char.value?.avatar_path));
const hero = computed(() => edition?.places[currentSessionId.value ?? ''] ?? currentCharacterName.value);
const persona = computed(() => activeMaskBadge.value || '我');
const traveler = computed(() => edition?.portraits[persona.value]);
const controls = computed<Record<string, MenuAction>>(() =>
  menuActions(chat, () => open('theme'), () => open('greeting'), toggleHtml));
const expanded = ref(false);
const quickMode = computed(() => quickBar.config.value.displayMode);
watch([quickMode, () => quickBar.config.value.enabled, () => store.chatRevision], () => { expanded.value = false; });
const away = ref(false);
type Canvas = typeof import('../ChatWindow.vue').default;
const ChatWindow = shallowRef<Canvas>();
const canvas = shallowRef<InstanceType<Canvas>>();
function startSlash(): ((result: SlashExecResult) => boolean) | undefined {
  const host = canvas.value;
  if (!host || !canBind.value || safeModeActive.value || !chat.currentScriptAuthorized.value) return;
  const update = host.beginSlashVarUpdate?.();
  return result => {
    if (host !== canvas.value || !canBind.value || safeModeActive.value || !chat.currentScriptAuthorized.value) return false;
    if (typeof result.variables_changed === 'boolean') update?.(result);
    for (const event of result.events ?? []) host.emitSlashEvent(event.name, ...event.args);
    return true;
  };
}
const canvasLayer = shallowRef<HTMLElement>();
const canBind = computed(() => !store.chatUnavailable && !input.restoring.value);
const canvasFailed = ref(false);
watch([() => store.currentCharacterId, currentSessionId, chat.renderHtml, safeModeActive], () => {
  canvasFailed.value = false;
});
const interactive = computed(() => canBind.value && !safeModeActive.value && !canvasFailed.value &&
  (!!activeScriptPanel.value || (!!store.currentCharacterId && chat.renderHtml.value &&
    ((store.messages.length > 0 && chat.frontend.value) || hasCardScripts.value) && !editing.value)));
const needsCanvas = computed(() => !!stage.value && interactive.value);
const bounds = useCanvasBounds(stream, interactive);
const canvasBlocked = computed(() => !interactive.value || !bounds.value || !!page.value || away.value ||
  covered.value || traceOverlay.value || sectionOpen.value);
const offerHtml = computed(() => canBind.value && !safeModeActive.value && chat.renderHintVisible.value);
const offerJs = computed(() => (interactive.value && chat.jsAuthHintVisible.value) ||
  (pendingMvu.value && canBind.value && !safeModeActive.value && !chat.jsHintDismissed.value &&
    !chat.currentScriptAuthorized.value && !editing.value));
watch(() => store.chatRevision, () => { if (activeScriptPanel.value) closeScriptPanel(); }, { flush: 'sync' });
watch(activeScriptPanel, panel => {
  if (!panel) return;
  if (safeModeActive.value || !canBind.value || (panel.scope === 'character' && !chat.currentScriptAuthorized.value)) {
    closeScriptPanel();
    showToast('请先加载会话并确认脚本授权。', 'info');
    return;
  }
  canvasFailed.value = false;
}, { immediate: true, flush: 'sync' });
watch(needsCanvas, async (wanted, _, cleanup) => {
  if (!wanted || ChatWindow.value) return;
  let current = true;
  cleanup(() => { current = false; });
  try {
    const loaded = await import('../ChatWindow.vue');
    if (current) ChatWindow.value = loaded.default;
  } catch {
    if (!current) return;
    canvasFailed.value = true;
    closeScriptPanel();
    showToast('卡片加载失败，已显示文字。', 'error');
  }
}, { immediate: true });
function toggleHtml() {
  if (editing.value || canvas.value?.editingId) {
    showToast('请先保存或取消正在编辑的消息。', 'info');
    return;
  }
  store.toggleRenderHtml();
}
function showReader(show: boolean) {
  close();
  away.value = !show;
  void nextTick(() => {
    const buttons = stage.value?.querySelectorAll<HTMLButtonElement>(show ? '#chat > header .hleft button' : '#away button');
    if (buttons) [...buttons].find(button => button.offsetWidth)?.focus();
  });
}
const quick = quickBar.visibleItems;
const icons: Record<string, string> = { scripts: 'code-xml', quickReplies: 'zap', settings: 'settings', toggleTheme: 'palette',
  attachFile: 'paperclip', branchTree: 'git-branch', newSession: 'message-circle-plus' };
const sent = ref(false);
let release: number | undefined;
watch(generating, async active => {
  if (!active || store.messages.at(-1)?.role !== 'user') return;
  const t = textareaRef.value;
  const start = t?.offsetHeight ?? 0;
  sent.value = true;
  window.clearTimeout(release);
  release = window.setTimeout(() => { sent.value = false; }, 650);
  await nextTick();
  if (!t?.isConnected || text.value || prefersReducedMotion()) return;
  const end = t.offsetHeight;
  if (start > end) t.animate([{ height: start + 'px' }, { height: end + 'px' }],
    { id: 'shrinkDraft', duration: 190, easing: 'ease-out' });
});
const messageRows = ref<InstanceType<typeof ReaderRows>>();
let jumpRequest = 0;
async function jumpToMessage(event: Event) {
  const detail = (event as CustomEvent<{
    characterId: string; sessionId: string; messageId: number; revision: number;
  }>).detail;
  if (!detail || !Number.isSafeInteger(detail.messageId) || detail.messageId <= 0) return;
  const matches = () => !store.chatUnavailable && detail.characterId === store.currentCharacterId &&
    detail.sessionId === store.currentSessionId && detail.revision === store.chatRevision;
  if (!matches() || !store.messages.some(m => m.id === detail.messageId)) return;
  const request = ++jumpRequest;
  const current = () => request === jumpRequest && matches();
  close();
  await nextTick();
  if (!current()) return;
  if (interactive.value) {
    if (canvas.value) await canvas.value.reveal(detail.messageId, current);
    else queuedJump.value = { id: detail.messageId, current };
    return;
  }
  if (!messageRows.value) return;
  atBottom = false;
  nextMessage.value = true;
  await messageRows.value.reveal(detail.messageId, current);
}
const queuedJump = shallowRef<{ id: number; current: () => boolean }>();
watch(canvas, view => {
  const jump = queuedJump.value;
  if (view && jump) {
    queuedJump.value = undefined;
    if (jump.current()) void view.reveal(jump.id, jump.current);
  }
}, { flush: 'post' });
window.addEventListener('kedai:jump-message-floor', jumpToMessage);
const working = computed(() => generating.value || sending.value || input.restoring.value);
const pending = computed(() => generating.value && !store.messages.at(-1)?.streaming);
const selected = computed(() => page.value === 'actions' ? store.messages.find(m => m.id === actionId.value) : undefined);
let releaseTheme: (() => void) | undefined;
let stopSafeArea: (() => void) | undefined;
function mountFrame(e: Event) {
  const frame = e.target as HTMLIFrameElement;
  const doc = frame.contentDocument;
  const target = doc?.getElementById('stage');
  if (!doc || !target) return;
  stopSafeArea?.();
  stopSafeArea = observeSafeArea(document.documentElement, doc.documentElement);
  releaseTheme?.();
  releaseTheme = attachReaderTheme(doc);
  ready.value = frame;
  stage.value = target;
  doc.addEventListener('keydown', keydown);
  doc.addEventListener('focusin', keepDrawerFocus);
  void nextTick(() => {
    resizeDraft();
    if (store.messages.length > 3) latest();
    // 阅读框架的 load 早于传送内容就位。此时输入区已随 Vue 更新完毕。
    emit('frameReady');
  });
}
// 外层只在开合时过渡。切换内页仍重建表单，滚动和焦点由 useReaderLayers 恢复。
// 连接草稿的退出确认可能异步结束。等设置真正关闭后，才允许一起收起来源。
let dismissStack = false;
function setDismissTarget(all: boolean) { dismissStack = all; }
watch(sectionOpen, open => {
  if (!open && dismissStack) close();
  dismissStack = false;
});
function retirePanel(el: Element) {
  // 退场阶段 DOM 仍在，避免 Tab 和连点落到旧表单。
  el.setAttribute('inert', '');
}
// 结束后及时清理翻页方向，避免确认返回时 v-show 再次触发旧的入场。
function finishTurn(event: AnimationEvent) {
  if (['reader-next', 'reader-prev', 'reader-up', 'reader-across', 'reader-return'].includes(event.animationName)) {
    turn.value = '';
  }
}
const drawer = ref<InstanceType<typeof Pages>>();
const searchText = ref('');
function close() {
  if (!drawer.value?.intercept(() => { stack.value = []; })) stack.value = [];
}
function back() {
  if (away.value) return;
  if (tracing.value) store.collapseAgentPanel();
  else if (page.value) {
    if (!drawer.value?.intercept(() => stack.value.pop())) stack.value.pop();
  }
  else if (expanded.value) expanded.value = false;
  else if (editing.value) editing.value = 0;
  else if (phone.value) phone.value = false;
  else open('leave');
}
function systemBack(e: Event) {
  if (covered.value || !stage.value || (document.activeElement !== ready.value &&
      !canvasLayer.value?.contains(document.activeElement) && !tracePane.value?.contains(document.activeElement))) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  if (slashMenuOpen.value) input.closeSlashMenu();
  else if (slashReply.value && !page.value) input.closeSlashReply();
  else back();
}
// 首次打开时焦点还在主文档，已有外层弹窗时由该弹层处理返回。
function outerEscape(e: KeyboardEvent) {
  if (e.key !== 'Escape' || e.isComposing || e.defaultPrevented || !stage.value ||
      (document.activeElement !== document.body && !canvasLayer.value?.contains(document.activeElement)) || document.querySelector('.sv-modal-mask,.kd-dialog-mask,[aria-modal="true"]')) return;
  e.preventDefault();
  back();
}
window.addEventListener('keydown', outerEscape);
window.addEventListener('kedai:back', systemBack, true);
function drawerControls() {
  const activeDrawer = stage.value?.querySelector<HTMLElement>('.drawer:not([inert])');
  return [...(activeDrawer?.querySelectorAll<HTMLElement>('button,input,textarea,select,summary') ?? [])]
    .filter(control => control.offsetWidth && !control.matches(':disabled') && !control.closest('[inert]'));
}
function keepDrawerFocus(e: FocusEvent) {
  if (covered.value || !page.value || !stage.value || sectionOpen.value) return;
  const target = e.target as HTMLElement | null;
  if (!target || !stage.value.contains(target) || target.closest('.drawer')) return;
  drawerControls()[0]?.focus({ preventScroll: true });
}
function keydown(e: KeyboardEvent) {
  if (covered.value || e.isComposing || e.defaultPrevented) return;
  if (e.key === 'Escape') {
    e.preventDefault();
    if (slashMenuOpen.value) input.closeSlashMenu();
    else if (slashReply.value && !page.value) input.closeSlashReply();
    else back();
  }
  if (e.key === 'Tab' && page.value) {
    const list = drawerControls();
    if (list.length && stage.value?.ownerDocument.activeElement === (e.shiftKey ? list[0] : list.at(-1))) {
      e.preventDefault();
      (e.shiftKey ? list.at(-1) : list[0])?.focus();
    }
  }
}
function reviewAuthorization() {
  store.openToolAuthorization();
  close();
}
function open(id: string): void {
  if (!drawer.value?.intercept(() => navigate(id))) navigate(id);
}
function navigate(id: string): void {
  if (id === 'trace' || id === 'diagnostics') {
    traceFromMenu.value = true;
    controls.value.diagnostics.run();
    return;
  }
  if (tracing.value) store.hideAgentPanel();
  if (['search','settings','sessions','characters'].includes(id)) searchText.value = '';
  // 兼容之前保存的快捷入口。
  if (id === 'prompt' || id === 'presets' || id === 'legacyOrder') id = 'preset';
  if (id === 'new' && (!store.currentCharacterId || working.value)) return;
  if (id === 'new' && currentGreetings.value.length < 2) {
    close();
    if (!working.value) void store.newSession();
    return;
  }
  if (id === 'attachFile') { close(); fileInput.value?.click(); return; }
  if (id === 'custom') { expanded.value = false; openQuickBarManager(); return; }
  if (id === 'manageReplies') id = 'quickReplies';
  if (id === 'routeGuard') id = 'diagnostics';
  if (id === 'info') id = 'about';
  if (id === 'toggleTheme') { toggleDarkMode(); return; }
  if (id === 'exit' && !inTauri) { showReader(false); return; }
  if (id === 'import') { if (!importing.value) attach.value?.click(); return; }
  if (id === 'newSession') return open('new');
  if (id === 'branchTree') return open('branch');
  const local = ['theme','sessions','characters','greeting','new','preset','settings','side','tools','actions','search','more','leave','manage','export'];
  const action = controls.value[id];
  if (action && !local.includes(id)) {
    if (action.disabled) return;
    // 原生弹窗关闭后，保留阅读来源与搜索位置。
    if (['clear','book','jsonl','markdown','html'].includes(id)) stack.value = [];
    action.run();
    return;
  }
  push(id);
}
function doQuick(item: (typeof quick.value)[number]) {
  expanded.value = false;
  if (item.kind === 'prompt') input.onQuickBarPrompt(item.payload || '', !!item.autoSend);
  else if (item.builtinAction) {
    const id = item.builtinAction === 'assets' ? 'extensions' : item.builtinAction;
    if (controls.value[id]?.disabled) {
      showToast('请先选择角色并进入会话。', 'info');
      return;
    }
    open(id);
  }
}
function runScript(entry: ScriptShortcut) {
  const current = () => canBind.value && !safeModeActive.value && scriptShortcuts.value.includes(entry);
  if (!current()) return;
  expanded.value = false;
  void activateScriptShortcut(entry, current);
}
async function runExtension(run: () => void) {
  // 收起时原按钮会卸载。预先把焦点交给保留的入口，插件异步弹窗关闭后仍有返回点。
  if (expanded.value && quickMode.value === 'collapsible') {
    stage.value?.querySelector<HTMLButtonElement>('.quick .expandQuick')?.focus({ preventScroll: true });
  }
  expanded.value = false;
  try { await run(); }
  catch { showToast('扩展按钮执行失败', 'error'); }
}
async function importRole(e: Event) {
  const el = e.target as HTMLInputElement;
  const file = el.files?.[0];
  el.value = '';
  if (!file || importing.value || working.value) return;
  importing.value = true;
  importNotice.value = '';
  const origin = page.value;
  const owner = store.currentCharacterId;
  try {
    const record = await store.uploadCharacter(file);
    if (store.currentCharacterId !== record.id || !canBind.value || covered.value || page.value !== origin) return;
    if (origin === 'characters' || origin === 'side') close();
    await nextTick();
    if (!page.value && !covered.value && !interactive.value && canBind.value &&
        store.currentCharacterId === record.id) textareaRef.value?.focus({ preventScroll: true });
  } catch (error) {
    if (owner !== store.currentCharacterId) return;
    const hint = error instanceof LocalImportError ? error.message : '导入未完成。请检查角色卡文件或资料库状态后重试。可选 PNG、JPEG、WebP、JSON 或 CHARX。';
    if (firstCard.value && !origin && !store.messages.length) importNotice.value = hint;
    else showToast(hint, 'error');
  } finally {
    importing.value = false;
  }
}
async function action(id: number, op: string) {
  const m = store.messages.find(item => item.id === id);
  if (!m) return;
  if (op === 'actions') { actionId.value = id; open(op); return; }
  close();
  if (op === 'copy') {
    try { await navigator.clipboard.writeText(m.content); showToast('已复制', 'success'); }
    catch { showToast('剪贴板不可用，请选中文字复制', 'error'); }
    return;
  }
  if (working.value) return;
  const sid = currentSessionId.value;
  const revision = store.chatRevision;
  const count = store.messages.length;
  const following = count - store.messages.indexOf(m) - 1;
  const current = () => !working.value && store.chatRevision === revision && currentSessionId.value === sid &&
    store.messages.length === count && store.messages.includes(m);
  if (op === 'edit') { rewrite.value = m.content; editing.value = id; return; }
  if (op === 'illustrate' && sid) {
    if (!images.enabled) {
      showToast('请先开启并配置生图引擎', 'info');
      store.openSettingsAt('imageGen');
      return;
    }
    await images.generateForMessage({ sessionId: sid, messageId: id, swipeIndex: Math.max(0, swipePosition(m) - 1) });
    return;
  }
  if (op === 'save' && rewrite.value.trim()) { await store.updateMessage(id, rewrite.value); editing.value = 0; }
  if (op === 'fork') await store.forkFromMessage(id);
  if (op === 'remove' && await askConfirm('确定删除这条消息？') && current()) await store.removeMessage(id);
  if (op === 'continue') await store.continueMessage(id);
  if (op === 'resend' || op === 'rewrite') {
    if (following && !await askConfirm('将在新分支重发，保留原会话和后面的 ' + following + ' 条消息。继续吗？')) return;
    if (!current()) return;
    await store.resendMessage(id, op === 'rewrite' ? rewrite.value : undefined);
    editing.value = 0;
  }
  if (op === 'regenerate' && canRegenerate(store.messages, id)) {
    if (following && !await askConfirm('重新生成会删除后面的 ' + following + ' 条消息，确定继续？')) return;
    if (current()) await store.regenerateMessage(id);
  }
}
// 远距离跳回末尾后，旧行换成占位可能改变总高度。只在刚刚确实贴底时校正，避免打断向上阅读。
let atBottom = false;
function latest() {
  const el = stream.value;
  if (el) {
    el.scrollTop = el.scrollHeight;
    atBottom = true;
  }
  nextMessage.value = false;
}
watch(interactive, async on => {
  nextMessage.value = false;
  if (on) return;
  queuedJump.value = undefined;
  await nextTick();
  if (store.messages.length > 3) latest();
});
function onScroll() {
  const el = stream.value;
  if (!el) return;
  const gap = el.scrollHeight - el.scrollTop - el.clientHeight;
  atBottom = gap <= 4; // 容纳字体加载后几像素的排版偏差，向上翻阅时不抢位置。
  nextMessage.value = gap > Math.max(48, Math.min(160, el.clientHeight * .4));
}
watch([currentSessionId, () => store.loadingHistory], async ([sid, loading], [previous]) => {
  if (sid !== previous) {
    if (previous || !['settings','preset'].includes(page.value)) close();
    editing.value = 0;
  }
  if (!loading) {
    await nextTick();
    if (store.messages.length > 3) latest();
    else if (stream.value) stream.value.scrollTop = 0;
  }
});
watch(() => [store.messages.length, store.messages.at(-1)?.content.length, pending.value], async () => {
  if (!generating.value && !store.messages.at(-1)?.streaming && store.messages.at(-1)?.role !== 'user') return;
  const follow = !nextMessage.value || store.messages.at(-1)?.role === 'user';
  await nextTick();
  if (follow) latest();
});
function resizeDraft() {
  if (textareaRef.value?.isConnected) fitDraft(textareaRef.value, skin.value[1]);
}
watch(textareaRef, (t, _, onCleanup) => {
  if (t && typeof ResizeObserver !== 'undefined') onCleanup(observeDraftWidth(t, resizeDraft));
});
watch([text, skin], resizeDraft, { flush: 'post' });
watch(() => stack.value.length, (depth, from) => {
  if (depth < from) searchText.value = previousQuery();
});
onBeforeUnmount(() => {
  stopSafeArea?.();
  releaseTheme?.();
  ++jumpRequest;
  window.removeEventListener('kedai:jump-message-floor', jumpToMessage);
  window.removeEventListener('keydown', outerEscape);
  window.removeEventListener('kedai:back', systemBack, true);
  window.clearTimeout(release);
  ready.value?.contentDocument?.removeEventListener('keydown', keydown);
  ready.value?.contentDocument?.removeEventListener('focusin', keepDrawerFocus);
});
</script>

<template>
  <div class="sv-body">
    <!-- 仅注入随包编译的图标。外层设置与独立工具共用这一份定义。 -->
    <!-- eslint-disable-next-line vue/no-v-html -->
    <svg width="0" height="0" aria-hidden="true" style="position:absolute"><defs v-html="iconSymbols" /></svg>
    <!-- 安卓 WebView 在 inert 容器中创建滚动层后，首个触控可能失效。等启动遮罩退出再挂载。 -->
    <div class="reader-surface">
      <iframe v-if="!isAndroidTauri || store.splashDone" class="mori-volume" :class="{ 'reader-phone': phone, 'reader-stack': !!page }" :inert="covered || traceOverlay" title="森屿酒馆" :srcdoc="shell" @load="mountFrame" />
      <div
        v-if="needsCanvas && ChatWindow" ref="canvasLayer" class="reader-canvas"
        :class="{ concealed: !interactive || !bounds || !!page || away }"
        :style="bounds || undefined" :inert="canvasBlocked" :aria-hidden="canvasBlocked">
        <ChatWindow ref="canvas" :key="store.chatRevision" @open="open" />
      </div>
    </div>
  </div>
  <div
v-show="tracing" ref="tracePane" class="reader-trace"
    :class="{ 'sv-modal-mask readerSectionMask': tracing, readerPreview: phone, readerNested: !!page }"
    :role="tracing ? 'dialog' : undefined" :aria-modal="tracing || undefined" aria-label="问题排查"
    @click.self="store.collapseAgentPanel(); close()">
    <section class="readerSection" data-section="diagnostics">
      <div class="sectionHead reader-window-head">
        <button type="button" aria-label="上一级" @click="store.collapseAgentPanel()"><Icon name="arrow-left" /></button>
        <h2><Icon name="terminal" />问题排查</h2>
        <button type="button" aria-label="关闭" class="close-diagnostics" data-reader-trace-close @click="store.collapseAgentPanel(); close()"><Icon name="x" /></button>
      </div>
      <AgentPanel v-if="AgentPanel" />
      <div v-else-if="tracing" class="sectionBody">
        <template v-if="traceFailed">
          <p role="alert">暂时无法打开问题排查。</p>
          <button type="button" class="sv-btn primary" @click="loadTrace">重试</button>
        </template>
        <p v-else role="status">正在打开问题排查…</p>
      </div>
    </section>
  </div>
  <Teleport v-if="stage" :to="stage">
    <div id="app" :inert="!!page || away">
      <aside ref="sidebar" :inert="settings.folded">
        <Library v-if="sidebarReady" :book="book" @open="open" @close="close" />
      </aside>
      <div id="chat">
        <header>
          <div class="hleft">
            <button class="ib mobile" aria-label="角色库和会话" @click="open('side')"><Icon name="menu" /></button>
            <button v-if="settings.folded" class="ib desktop" aria-label="展开侧栏" @click="settings.folded = false"><Icon name="panel-left" /></button>
            <button class="who" :aria-label="char ? '角色档案' : '角色库'" @click="open(char ? 'character' : 'characters')">
              <Face :url="avatar" :name="currentCharacterName || '森'" :size="39" />
              <span class="names"><b>{{ currentCharacterName || '森屿酒馆' }} <Icon name="chevron-down" :size="14" /></b><small>{{ active?.title || '选择会话' }}</small></span>
            </button>
          </div>
          <div class="hright">
            <button class="ib compactTheme" aria-label="切换主题" @click="open('theme')"><Icon name="palette" /></button>
            <div class="topPills"><Bindings :chat="chat" @open="open" /></div>
            <button class="toolBtn" title="酒馆工具箱" aria-label="酒馆工具箱" @click="open('tools')"><Icon name="layout-grid" :size="18" /><span>工具箱</span></button>
            <button class="ib" aria-label="更多会话操作" @click="open('more')"><Icon name="ellipsis" /></button>
          </div>
        </header>
        <div class="mobile subPills">
          <Bindings :chat="chat" @open="open" />
          <button class="ib themeShortcut" aria-label="切换主题" @click="open('theme')"><Icon name="palette" /></button>
          <button class="ib sessionShortcut" title="切换会话" aria-label="切换会话" @click="open('sessions')"><Icon name="history" /></button>
        </div>
        <div v-if="offerHtml || offerJs || canvasFailed" class="cardTools" role="group" aria-label="角色卡显示">
          <button v-if="canvasFailed" class="quickBtn" @click="canvasFailed = false">重新加载卡片</button>
          <template v-else-if="offerHtml">
            <button class="quickBtn" :disabled="!!editing" @click="chat.enableRenderFromHint">开启 HTML 查看卡片</button>
            <button class="ib" aria-label="关闭卡片提示" @click="chat.dismissRenderHint"><Icon name="x" /></button>
          </template>
          <template v-else-if="offerJs">
            <button class="quickBtn" @click="chat.confirmScriptAuthorization">查看并授权角色卡 JS</button>
            <button class="ib" aria-label="关闭脚本提示" @click="chat.dismissJsAuthHint"><Icon name="x" /></button>
          </template>
        </div>
        <section id="stream" ref="stream" :class="{bubbleReader:store.chatLayoutStyle === 'bubble'}" :inert="interactive" :tabindex="interactive ? -1 : 0" aria-label="聊天记录" @scroll="onScroll">
          <p v-if="interactive && !ChatWindow" role="status" class="tip">正在加载卡片…</p>
          <div v-else-if="!interactive" class="column">
            <div v-if="settings.showArt" class="cover">
              <div aria-hidden="true" class="scene" :class="sceneFor(edition?.places, currentSessionId, store.characters.findIndex(c => c.id === char?.id))" />
              <div class="caption">
                <small><Icon :name="skin[4]" :size="14" /> {{ edition?.places[currentSessionId || ''] ? '第 01 章' : '当前会话' }}</small>
                <h1>{{ active?.title || currentCharacterName || '森屿酒馆' }}</h1>
                <span><Icon name="map-pin" :size="14" /> {{ hero }}</span>
              </div>
            </div>
            <ReaderRows
              v-if="stream" ref="messageRows" v-slot="{ message: m, mine, speaker }" :stream="stream" :session="currentSessionId"
              :messages="store.messages" :editing="editing" :name="currentCharacterName" :avatar="avatar"
              @reflow="atBottom && latest()">
              <Face :url="mine ? traveler : speaker.avatarUrl || undefined" :name="mine ? persona : speaker.name" :size="42" />
              <div class="text">
                <div class="speaker">
                  <b :title="mine ? persona : speaker.name">{{ mine ? persona : speaker.name }}</b><small v-if="mine && persona !== '我'">我</small>
                  <time v-if="settings.showTime && m.created_at">{{ clockLabel(m.created_at) }}</time>
                  <div v-if="m.id > 0" class="actions">
                    <button class="ib" aria-label="复制本条" @click="action(m.id,'copy')"><Icon name="copy" /></button>
                    <button class="ib" aria-label="只改文字" :disabled="working" @click="action(m.id,'edit')"><Icon name="pencil" /></button>
                    <button class="ib" aria-label="从这里开分支" :disabled="working" @click="action(m.id,'fork')"><Icon name="git-branch" /></button>
                    <button class="ib" aria-label="更多消息操作" @click="action(m.id,'actions')"><Icon name="ellipsis" /></button>
                  </div>
                </div>
                <template v-if="editing === m.id && editing">
                  <textarea id="editText" v-model="rewrite" aria-label="编辑文字" rows="4" />
                  <div class="pair right readerEdit">
                    <button v-if="mine" class="outline" :disabled="!rewrite.trim() || working" @click="action(m.id,'rewrite')">{{ m.id === store.messages.at(-1)?.id ? '保存并重发' : '保存并从这里分支重发' }}</button>
                    <button class="outline" @click="editing = 0">取消</button>
                    <button class="primary" :disabled="!rewrite.trim() || working" @click="action(m.id,'save')">保存编辑</button>
                  </div>
                </template>
                <ReaderText v-else :text="m.content_display ?? m.content" :mine="mine" />
                <MessageExtras
                  :message="m" :busy="working" :speaker="speaker.name"
                  :retry="m.id === store.messages.at(-1)?.id && canRegenerate(store.messages,m.id)"
                  @params="open('params')" @retry="action(m.id,'regenerate')" />
              </div>
            </ReaderRows>
            <p v-if="input.restoring.value && !store.messages.length" class="empty" role="status">
              {{ store.chatLoadFailure && !store.loadingHistory ? '会话加载失败，请重试。草稿仍保留在本机。' : '正在恢复会话…' }}
            </p>
            <div v-else-if="!store.messages.length && !working && firstCard" class="empty firstCard">
              <p>{{ char ? '可以直接和系统助手聊天，也可以导入一张角色卡。' : '选择或导入一张角色卡，开始新的故事。' }}</p>
              <div>
                <button type="button" class="primary" :disabled="importing" @click="open('import')">
                  <Icon name="upload" :size="16" />{{ importing ? '导入中…' : '导入角色卡' }}
                </button>
                <button type="button" class="outline" :disabled="importing" @click="open('characters')">打开角色库</button>
              </div>
              <p v-if="importNotice" class="tip" role="alert">{{ importNotice }}</p>
            </div>
            <p v-else-if="!store.messages.length && !working" class="empty">发一条消息，开始新的故事。</p>
            <p v-if="pending" class="tip" role="status">{{ currentCharacterName }} 正在回复…</p>
            <button v-if="store.lastError" class="row danger" @click="store.dismissLastError()">{{ store.lastError.message }} · 关闭</button>
          </div>
        </section>
        <div class="composer" @dragover.prevent @drop.prevent="input.onDropFiles">
          <div class="column">
            <div v-if="pendingAuthorization" class="tip" role="status">
              工具正在等待授权。<button class="linky" @click="reviewAuthorization">查看请求并决定</button>
            </div>
            <GroupChatBar v-if="currentSessionId" :key="currentSessionId" />
            <CardScriptButtonsBar
              v-if="canBind && (!quickBar.config.value.enabled || !quickBar.config.value.includeCardScripts)"
              :panel-scripts="panels" :show-card-buttons="store.currentScriptAuthorized && !safeModeActive" />
            <div class="shortcuts">
              <div class="quick" role="toolbar" aria-label="自定义快捷栏">
                <button v-if="quickBar.config.value.enabled && quickBar.config.value.displayMode === 'collapsible'" class="quickBtn expandQuick" :aria-expanded="expanded" @click="expanded = !expanded">
                  <Icon name="chevron-right" :size="14" />{{ expanded ? '收起' : '展开快捷栏' }}
                </button>
                <template v-if="quickBar.config.value.enabled && (expanded || quickBar.config.value.displayMode === 'always')">
                  <button v-for="entry in scriptShortcuts" :key="'script-' + entry.key" class="quickBtn is-card" :title="entry.title" @click="runScript(entry)">
                    <ScriptPanelIcon :icon="entry.panel?.icon" /><span>{{ entry.label }}</span>
                  </button>
                  <button v-for="act in quickBar.runtimeActions.value" :key="'ext-' + act.id" class="quickBtn" :title="act.title" @click="runExtension(act.onClick)">
                    <span v-if="act.icon" aria-hidden="true">{{ act.icon }}</span><Icon v-else name="puzzle" :size="17" /><span>{{ act.label }}</span>
                  </button>
                  <button v-for="item in quick" :key="item.id" class="quickBtn" :title="item.kind === 'prompt' ? item.payload : item.label" @click="doQuick(item)">
                    <span v-if="item.kind === 'prompt' && item.icon" aria-hidden="true">{{ item.icon }}</span>
                    <Icon v-else :name="icons[item.builtinAction || ''] || controls[item.builtinAction || '']?.icon || 'zap'" :size="17" /><span>{{ quickLabel(item) }}</span>
                  </button>
                  <span v-if="!quick.length && !scriptShortcuts.length && !quickBar.runtimeActions.value.length" class="tip">暂无快捷操作</span>
                  <button class="quickBtn" @click="quickBar.setDisplayMode(quickMode === 'always' ? 'collapsible' : 'always')">
                    {{ quickMode === 'always' ? '折叠快捷栏' : '常驻显示' }}
                  </button>
                </template>
                <button class="ib addQuick" aria-label="自定义快捷栏" @click="open('custom')"><Icon name="plus" /></button>
              </div>
              <button class="latest" :hidden="!nextMessage" aria-label="回到最新消息" @click="latest"><Icon name="arrow-down" :size="16" /><span>回到最新</span></button>
            </div>
            <input ref="fileInput" hidden type="file" multiple @change="input.onFilePicked" />
            <input ref="attach" hidden type="file" :accept="isAndroid ? undefined : '.png,.json,.charx,.jpg,.jpeg,.webp'" @change="importRole" />
            <p v-if="draftStorageFailed" role="alert">本机草稿存储不可用，关闭前请复制文字。</p>
            <div v-if="attachments.length" class="readerFiles">
              <span class="tip">关闭后需要重新添加未发送的附件。</span>
              <button v-for="(file,i) in attachments" :key="i" class="quickBtn" :aria-label="'移除附件 ' + file.name" @click="input.removeAttachment(i)">
                <img v-if="input.getFilePreview(file)" :src="input.getFilePreview(file)!" alt="" />
                <span class="cut">{{ file.name }}</span><Icon name="x" :size="14" />
              </button>
            </div>
            <div v-if="slashMenuOpen" class="slashList" role="group" aria-label="可用命令">
              <button
                v-for="(opt,i) in slashFiltered" :key="opt.name" class="row" :class="{selected: i === slashIndex}"
                type="button" @pointerdown.prevent @click="input.applySlash(opt.name)">
                <strong>/{{ opt.name }} {{ opt.params }}</strong><span>{{ opt.description }}</span>
              </button>
            </div>
            <div v-else-if="slashReply" class="slashReply" :role="slashReply.error ? 'alert' : 'status'">
              <pre>{{ slashReply.text }}</pre>
              <button class="ib" type="button" aria-label="关闭命令结果" @click="input.closeSlashReply()"><Icon name="x" /></button>
            </div>
            <div class="inputBox" :class="{ writing: !!text.trim(), sent }">
              <textarea
                id="draft" ref="textareaRef" v-model="text" rows="1" aria-label="输入消息" placeholder="说点什么，继续故事……"
                @input="input.updateSlashMenu" @blur="input.closeSlashMenu" @keydown="input.onKeydown" @paste="input.onPaste"
                @compositionstart="composing = true" @compositionend="composing = false" />
              <span class="draftArt" aria-hidden="true"><Duskorbit /></span><span class="draftMeasure" aria-hidden="true" />
              <div class="composeBottom">
                <button class="modelBtn" aria-label="切换模型" @click="open('model')"><Icon name="cpu" :size="16" /><span>{{ model || '选择模型' }}</span><Icon name="chevron-down" :size="13" /></button>
                <button class="ib" aria-label="生成参数" @click="open('params')"><Icon name="sliders-horizontal" /></button>
                <button class="ib" aria-label="添加附件" @click="open('attachFile')"><Icon name="paperclip" /></button>
                <span class="counter">{{ store.connStatus === 'ok' ? '已连接' : store.connStatus === 'fail' ? '未连接' : '检测中' }}</span>
                <button
                  v-if="generating" class="send stop" :disabled="stopping"
                  :title="stopping ? '正在停止…' : '停止生成'" @click="store.stop()">
                  <Icon name="send" :size="17" /><span>{{ stopping ? '停止中' : '停止' }}</span>
                </button>
                <button v-else class="send" :disabled="!char || working || (!text.trim() && !attachments.length)" @pointerdown.prevent @click="input.send()"><Icon name="send" :size="17" /><span>发送</span></button>
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>
    <Transition name="reader-drawer" @before-leave="retirePanel">
      <div v-if="page" class="reader-layers" :class="{ obscured, 'section-source': sectionOpen || tracing }" @animationend="finishTurn">
        <Pages
          ref="drawer" :key="page" :class="turn" :initial-sessions="restoredSessions" :covered="covered" :search-text="searchText"
          :page="page" :editing="!!editing" :book="book" :chat="chat" :input="input" :items="controls"
          :selected="selected" :nested="stack.length > 1" @search="searchText = $event"
          @open="open" @close="close" @back="back" @action="action" />
      </div>
    </Transition>
    <section v-if="away" id="away" aria-label="已离开酒馆">
      <div class="bio">
        <Logo /><h2>已离开酒馆</h2>
        <p class="tip">会话仍在。回到酒馆可继续阅读，也可以关闭这个标签页。</p>
        <button class="primary full" @click="showReader(true)">回到酒馆</button>
      </div>
    </section>
    <Teleport v-if="phone && !away" :to="stage.ownerDocument.body"><button id="exitPhone" @click="phone = false">返回桌面</button></Teleport>
  </Teleport>
  <Transition :name="page ? 'reader-inline' : 'sv-sheet'" @before-leave="retirePanel">
    <ReaderSection
      v-if="sectionOpen" :nested="!!page" :preview="phone"
      :items="controls" @dismiss="setDismissTarget" @preset="open('preset')" @index="page !== 'settings' && open('settings')" />
  </Transition>
  <Transition name="sv-modal" @before-leave="retirePanel">
    <AuthorNote v-if="authorNoteOpen" :open="true" :session-id="currentSessionId" @close="authorNoteOpen = false" />
  </Transition>
  <Transition name="sv-modal" @before-leave="retirePanel">
    <Inspector v-if="promptInspectorOpen" :open="true" @close="promptInspectorOpen = false" />
  </Transition>
</template>

<style scoped>
.reader-surface { display:flex; position:relative; min-height:0; min-width:0; flex:1; overflow:hidden; }
.reader-canvas { position:absolute; display:flex; overflow:hidden; min-width:0; min-height:0; isolation:isolate; }
.reader-canvas.concealed { visibility:hidden; pointer-events:none; }
.mori-volume { display:block; flex:1 1 auto; width:100%; height:100%; min-height:0; min-width:0; border:0; }

</style>
