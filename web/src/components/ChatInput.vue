<script setup lang="ts">
// 底部输入区:多行文本域,Enter 发送 / Shift+Enter 换行;
// slash 联想(输入 / 开头时下拉补全命令)+ 快速回复(快捷填入常用消息);
// 最底部工具栏:模式切换 + 授权模式 + 模型选择 + 文件上传
import { ref, computed, onMounted, onUnmounted, watch, nextTick, defineAsyncComponent } from 'vue';
import { useAppStore } from '../store';
import { storeToRefs } from 'pinia';
import * as api from '../api';
import type { AgentMode } from '../api';
import { filterCommands, wordBeforeCursor } from './slashSuggest';
import { useComposerDraftsStore } from '../stores/composerDrafts';
import { showToast } from '../composables/useFeedback';
import { useImageGenStore } from '../stores/imageGen';
import { parseImgSlashCommand } from '../utils/imageTags';
import { useSlidingIndicator } from '../composables/useSlidingIndicator';
import { isAndroid } from '../platform';
import { useQuickBar } from '../utils/quickBar';
const ModelPicker = defineAsyncComponent(() => import('./ModelPicker.vue'));
const GroupChatBar = defineAsyncComponent(() => import('./GroupChatBar.vue'));
const QuickBar = defineAsyncComponent(() => import('./QuickBar.vue'));

const store = useAppStore();
const { generating, stopping, currentCharacterId, currentSessionId, agentMode, authorizationMode, model, models, reasoningEffort, quickReplies } = storeToRefs(store);

const REASONING_OPTIONS = [
  { key: 'auto' as const, label: '默认' },
  { key: 'low' as const, label: '低' },
  { key: 'medium' as const, label: '中' },
  { key: 'high' as const, label: '高' },
];
const REASONING_LABELS: Record<'auto' | 'low' | 'medium' | 'high', string> = {
  auto: '默认',
  low: '低',
  medium: '中',
  high: '高',
};
const antiTruncHint = computed(() => (model.value ?? '').includes('抗截断'));
const drafts = useComposerDraftsStore();
const draft = computed(() => drafts.chatDraft(currentCharacterId.value, currentSessionId.value));

/** 授权三档:严格(读/写/删都需授权)/ 宽松(读/写放行,删需授权)/ 放行(仅系统路径写删需授权) */
const AUTH_MODES = [
  { key: 'strict' as const, label: '严格', title: '严格:读文件、写文件、删文件都需手动授权' },
  { key: 'loose' as const, label: '宽松', title: '宽松:读/写文件自动放行,删文件需授权' },
  { key: 'bypass' as const, label: '放行', title: '放行:仅写/删系统路径(如 C 盘)需授权,其余自动放行' },
];
const text = computed({ get: () => draft.value.text, set: (value: string) => drafts.setChatText(draft.value, value) });
const sending = computed(() => draft.value.sending);
const textareaRef = ref<HTMLTextAreaElement | null>(null);

/** 窄屏占位语(移动端观感复排 2026-11-06):桌面那句含 Enter/Shift+Enter 键盘语义,
 *  在手机上会折成两行长提示并占掉输入卡首屏高度;窄屏只保留发现性最强的 `/` 命令提示。 */
const narrowViewport = ref(false);
const composerPlaceholder = computed(() =>
  narrowViewport.value
    ? '输入消息…（/ 触发命令联想）'
    : '输入消息...(Enter 发送,Shift+Enter 换行;/ 触发命令联想)',
);
let narrowMq: MediaQueryList | null = null;
function syncNarrow(): void {
  narrowViewport.value = narrowMq?.matches ?? false;
}

/** 输入框自动增高:随内容撑开,上限 160px,超出后内部滚动;清空后回落 rows 初始高 */
function autoGrow(): void {
  const el = textareaRef.value;
  if (!el) return;
  el.style.height = 'auto';
  const nextH = Math.min(el.scrollHeight, 160);
  el.style.height = `${nextH}px`;
  el.style.overflowY = el.scrollHeight > 160 ? 'auto' : 'hidden';
}
// watch 覆盖全部 text 变更入口(手动输入、发送清空、快速回复填入、slash 补全)
watch(text, () => void nextTick(autoGrow));
// 窄屏初始 rows 由 2 收到 1(桌面键盘语义在手机上只是两行空高);断点切换后
// 重新量一次高度,避免横竖屏切换留下上一次的内联 height;切回桌面时顺手收起手机抽屉。
watch(narrowViewport, (isNarrow) => {
  if (!isNarrow) closeMobileDrawer();
  void nextTick(autoGrow);
});

/** 四档模式按钮(自定义模式需先在设置中启用执行流程) */
const MODES: Array<{ key: AgentMode; label: string; shortDesc: string; title: string }> = [
  { key: 'fast', label: 'FAST', shortDesc: '单步极速直出', title: '快速模式:单步直接生成' },
  { key: 'deep', label: 'DEEP', shortDesc: '草稿思考与润色', title: '深度模式:草稿(隐藏)→ 正文 → 批判与修改 → 归档与词条同步' },
  {
    key: 'agent',
    label: 'AGENT',
    shortDesc: '多轮工具自主调用',
    title:
      'Agent 模式:草稿(隐藏)→ 正文(完整工具调用 read/write/replace/agentgo/search 等,可多轮自主调用)→ 批判与修改 → 归档与词条同步',
  },
  { key: 'custom', label: 'CUSTOM', shortDesc: '按自定义流程执行', title: '自定义流程:按设置中的步骤序列执行(含步骤提示词/参数/工具)' },
];
const composerRootRef = ref<HTMLElement | null>(null);
const mobileDrawerOpen = ref(false);
const mobileQrOpen = ref(false);
const quickBar = useQuickBar();
const quickBarExpanded = ref(false);
const showCollapsibleQuickBarTrigger = computed(
  () => quickBar.config.value.enabled && quickBar.config.value.displayMode === 'collapsible',
);
const quickBarDesktopBadge = computed(() =>
  quickBar.config.value.enabled
    ? quickBar.visibleItems.value.length + quickBar.runtimeActions.value.length
    : 0,
);
const quickBarDesktopTitle = computed(() => {
  if (!quickBar.config.value.enabled) {
    return '打开自定义快捷栏（Quick Bar）：一键启用常用功能、挂件与快捷指令';
  }
  if (quickBar.config.value.displayMode === 'always') {
    return '自定义快捷栏常驻显示中（点击打开按钮管理与排序）';
  }
  return quickBarExpanded.value ? '收起自定义快捷栏' : '展开自定义快捷栏（Quick Bar）';
});
const hasMobileComposerTweaks = computed(() => agentMode.value !== 'fast' || reasoningEffort.value !== 'auto');
const modeSegRef = ref<HTMLElement | null>(null);
const authSegRef = ref<HTMLElement | null>(null);
const { hasThumb: modeHasThumb, thumbStyle: modeThumbStyle } = useSlidingIndicator(
  modeSegRef,
  () => `${agentMode.value}:${narrowViewport.value ? 1 : 0}`,
);
const { hasThumb: authHasThumb, thumbStyle: authThumbStyle } = useSlidingIndicator(
  authSegRef,
  () => `${authorizationMode.value}:${agentMode.value}`,
);
function closeMobileDrawer(): void {
  mobileDrawerOpen.value = false;
  mobileQrOpen.value = false;
}
function toggleMobileDrawer(): void {
  if (mobileDrawerOpen.value) {
    closeMobileDrawer();
    return;
  }
  quickBarExpanded.value = false;
  mobileDrawerOpen.value = true;
  if (quickReplies.value.length === 0) {
    void store.loadQuickReplies().catch(() => {});
  }
}
function toggleQuickBarPanel(): void {
  if (quickBarExpanded.value) {
    quickBarExpanded.value = false;
    return;
  }
  closeMobileDrawer();
  quickBarExpanded.value = true;
}
function onDesktopQuickBarClick(): void {
  if (!quickBar.config.value.enabled) {
    quickBar.setDisplayMode('collapsible');
    quickBar.setEnabled(true);
    quickBarExpanded.value = true;
    return;
  }
  if (quickBar.config.value.displayMode === 'always') {
    quickBar.openManager();
    return;
  }
  toggleQuickBarPanel();
}
function onQuickBarPrompt(payload: string, autoSend: boolean): void {
  const content = payload.trim();
  if (!content) return;
  text.value = text.value.trim() ? `${text.value}\n\n${content}` : content;
  if (autoSend && !generating.value && !draft.value.sending) {
    void send();
    return;
  }
  textareaRef.value?.focus();
}
function onOpenQuickBarManagerFromDrawer(): void {
  closeMobileDrawer();
  quickBar.openManager();
}
function toggleMobileQr(): void {
  syncQuickAutoSend();
  mobileQrOpen.value = !mobileQrOpen.value;
  if (mobileQrOpen.value && quickReplies.value.length === 0) {
    void store.loadQuickReplies().catch(() => {});
  }
}
function pickFileFromMobileDrawer(): void {
  closeMobileDrawer();
  fileInput.value?.click();
}
function onDocPointerDown(e: PointerEvent): void {
  const target = e.target as Node | null;
  if (quickMenuOpen.value && target && !quickWrapRef.value?.contains(target)) quickMenuOpen.value = false;
  if ((mobileDrawerOpen.value || quickBarExpanded.value) && target && !composerRootRef.value?.contains(target)) {
    const el = target instanceof Element ? target : null;
    if (el?.closest('.sv-mp-sheet, .sv-mp-backdrop, .sv-gs-sheet, .sv-gs-backdrop, .sv-gs-popover')) return;
    closeMobileDrawer();
    quickBarExpanded.value = false;
  }
}
function onDocKeydown(e: KeyboardEvent): void {
  if (e.key === 'Escape') {
    quickMenuOpen.value = false;
    closeMobileDrawer();
    quickBarExpanded.value = false;
  }
}
function onAndroidBack(e: Event): void {
  if (!mobileDrawerOpen.value && !quickMenuOpen.value && !quickBarExpanded.value) return;
  e.preventDefault();
  quickMenuOpen.value = false;
  closeMobileDrawer();
  quickBarExpanded.value = false;
}
function onCloseLocalModals(e: Event): void {
  if (!mobileDrawerOpen.value && !quickMenuOpen.value && !quickBarExpanded.value) return;
  quickMenuOpen.value = false;
  closeMobileDrawer();
  quickBarExpanded.value = false;
  e.preventDefault();
}

/** 附件 */
const attachments = computed(() => draft.value.attachments);
const fileInput = ref<HTMLInputElement | null>(null);
const UNSUPPORTED_BINARY_EXT = /\.(?:pdf|docx?|xlsx?|pptx?|zip|rar|7z|exe|dll|bin)$/i;
const composing = ref(false);

function appendPickedFiles(files: File[]): void {
  if (!files.length) return;
  const accepted: File[] = [];
  for (const f of files) {
    if (f.size > 10 * 1024 * 1024) {
      showToast(`文件「${f.name}」超过 10MB 限制`, 'error');
      continue;
    }
    if (!isImage(f) && UNSUPPORTED_BINARY_EXT.test(f.name)) {
      showToast(`暂不支持直接读取二进制文档「${f.name}」，请先转为纯文本/Markdown 或图片后再发送`, 'error');
      continue;
    }
    accepted.push(f);
  }
  if (accepted.length) {
    drafts.setChatAttachments(draft.value, [...attachments.value, ...accepted]);
  }
}

function onFilePicked(e: Event): void {
  const input = e.target as HTMLInputElement;
  const files = Array.from(input.files ?? []);
  input.value = '';
  appendPickedFiles(files);
}

function onPaste(e: ClipboardEvent): void {
  const items = Array.from(e.clipboardData?.items ?? []);
  const imgs: File[] = [];
  for (const item of items) {
    if (item.kind === 'file' && item.type.startsWith('image/')) {
      const f = item.getAsFile();
      if (f) imgs.push(f);
    }
  }
  if (imgs.length) {
    e.preventDefault();
    appendPickedFiles(imgs);
  }
}

function onDropFiles(e: DragEvent): void {
  const files = Array.from(e.dataTransfer?.files ?? []);
  if (files.length) appendPickedFiles(files);
}

function removeAttachment(index: number): void {
  const removed = attachments.value[index];
  drafts.setChatAttachments(draft.value, attachments.value.filter((_, i) => i !== index));
  if (removed) releasePreviews([removed]);
}

function isImage(file: File): boolean {
  return file.type.startsWith('image/');
}

/** 附件预览 URL 缓存(2026-10-02 视觉能力包 D2 修 blob 泄漏):
 *  原实现每次 getFilePreview 都 createObjectURL、模板对同一图两次调用(双倍泄漏)且全程
 *  无 revoke —— 改为每附件缓存一个 URL,移除/发送/卸载时统一 revoke。 */
const previewUrls = new Map<File, string>();

function getFilePreview(file: File): string | null {
  if (!isImage(file)) return null;
  const cached = previewUrls.get(file);
  if (cached) return cached;
  const url = URL.createObjectURL(file);
  previewUrls.set(file, url);
  return url;
}

function releasePreviews(files: readonly File[]): void {
  for (const f of files) {
    const url = previewUrls.get(f);
    if (url) {
      URL.revokeObjectURL(url);
      previewUrls.delete(f);
    }
  }
}

// 迟到回执可能由已卸载的输入组件处理；当前组件也回收被移除附件的本地预览。
watch(attachments, (files, previous) => releasePreviews(previous.filter((file) => !files.includes(file))));

/** 读取非图片文件为文本(既有「[文件: 名称]+正文」内联形态不变) */
function readFileText(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as string);
    reader.onerror = reject;
    reader.readAsText(file);
  });
}

/** 读取图片为 data URL(视觉能力包 D2:不再拼进正文,作为 attachments 载荷单独提交) */
function readImageDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as string);
    reader.onerror = reject;
    reader.readAsDataURL(file);
  });
}

async function send(): Promise<void> {
  const source = draft.value;
  const originalText = source.text;
  const value = originalText.trim();
  const files = [...source.attachments];
  const characterId = currentCharacterId.value;
  const sessionId = currentSessionId.value;
  if ((!value && !files.length) || generating.value || source.sending || !characterId) return;
  // 拦截 /img 斜杠命令：直接调用全栈生图，不走普通聊天发送
  const imgCmd = !files.length ? parseImgSlashCommand(value) : null;
  if (imgCmd && sessionId) {
    const imgStore = useImageGenStore();
    if (!imgStore.enabled) {
      showToast('请先在「生图工作台」开启并配置生图引擎', 'info');
      store.openSettingsAt('imageGen');
      return;
    }
    const lastAssistant = [...store.messages].reverse().find((m) => m.role === 'assistant' && m.id > 0);
    drafts.acceptChatSend(source, originalText, []);
    void imgStore.generateFromSlash({
      sessionId,
      targetMessageId: lastAssistant?.id,
      prompt: imgCmd.prompt,
      aspect: imgCmd.aspect,
      negative: imgCmd.negative,
      profileId: imgCmd.profileId,
    });
    return;
  }
  drafts.setSending(source, true);
  try {
    const parts: string[] = [];
    const payload: api.ChatAttachment[] = [];
    const sentFiles: File[] = [];
    for (const f of files.filter(isImage)) {
      try {
        payload.push({ name: f.name, mime: f.type || 'application/octet-stream', data_url: await readImageDataUrl(f) });
        parts.push(`[图片: ${f.name}]`);
        sentFiles.push(f);
      } catch {
        showToast(`读取图片「${f.name}」失败，已中止发送并保留草稿与附件，请重试`, 'error');
        return;
      }
    }
    for (const f of files.filter((file) => !isImage(file))) {
      parts.push(`[文件: ${f.name}]\n${await readFileText(f)}`);
      sentFiles.push(f);
    }
    const content = [value, ...parts].filter(Boolean).join('\n\n');
    // 文件读取期间切换会话时不向新会话误发；原会话草稿仍保留。
    if (!content || characterId !== currentCharacterId.value || sessionId !== currentSessionId.value) return;
    const outcome = await store.sendMessage(content, payload);
    if (!outcome.accepted) return;
    drafts.acceptChatSend(source, originalText, sentFiles);
    releasePreviews(sentFiles);
  } catch (err) {
    showToast(`发送失败，草稿已保留：${err instanceof Error ? err.message : '读取附件或提交消息失败'}`, 'error');
  } finally {
    drafts.setSending(source, false);
  }
}

function onKeydown(e: KeyboardEvent): void {
  // slash 联想菜单打开:↑↓ 导航、Enter/Tab 补全、Esc 关闭(补全命中前不触发发送)
  if (slashMenuOpen.value) {
    const list = slashFiltered.value;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      slashIndex.value = (slashIndex.value + 1) % list.length;
      return;
    }
    if (e.key === 'ArrowUp') {
      e.preventDefault();
      slashIndex.value = (slashIndex.value - 1 + list.length) % list.length;
      return;
    }
    if (e.key === 'Escape') {
      slashMenuOpen.value = false;
      return;
    }
    if (e.key === 'Enter' || e.key === 'Tab') {
      const hit = list[slashIndex.value];
      if (hit) {
        e.preventDefault();
        applySlash(hit.name);
        return;
      }
    }
  }
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && !composing.value && e.keyCode !== 229) {
    e.preventDefault();
    void send();
  }
}

// ===== 快速回复(阶段四 4b):快捷填入或直接发送常用消息 =====
const QUICK_AUTO_SEND_KEY = 'kedai.quick-reply-auto-send.v1';
const quickMenuOpen = ref(false);
const quickWrapRef = ref<HTMLElement | null>(null);
const quickAutoSend = ref(false);
function syncQuickAutoSend(): void {
  try {
    quickAutoSend.value = localStorage.getItem(QUICK_AUTO_SEND_KEY) === '1';
  } catch {
    quickAutoSend.value = false;
  }
}
function toggleQuickAutoSend(): void {
  quickAutoSend.value = !quickAutoSend.value;
  try {
    localStorage.setItem(QUICK_AUTO_SEND_KEY, quickAutoSend.value ? '1' : '0');
  } catch {
    /* 忽略 */
  }
}
/** 快捷列表:直接响应 store.quickReplies（在设置页增改后立刻生效，无需重启） */
const enabledQuickReplies = computed(() => quickReplies.value.filter((r) => r.enabled && r.content.trim()));

function toggleQuickMenu(): void {
  syncQuickAutoSend();
  quickMenuOpen.value = !quickMenuOpen.value;
  if (quickMenuOpen.value && quickReplies.value.length === 0) {
    void store.loadQuickReplies().catch(() => {});
  }
}

/** 点击条目:按开关选择「直接发送」或「填入输入框」 */
function fillQuickReply(r: api.QuickReplyRecord): void {
  const content = r.content.trim();
  if (!content) return;
  quickMenuOpen.value = false;
  closeMobileDrawer();
  if (quickAutoSend.value && !generating.value && !draft.value.sending) {
    text.value = text.value.trim() ? `${text.value}\n\n${content}` : content;
    void send();
    return;
  }
  text.value = text.value.trim() ? `${text.value}\n\n${content}` : content;
  textareaRef.value?.focus();
}

function openQuickRepliesManager(): void {
  quickMenuOpen.value = false;
  closeMobileDrawer();
  store.openSettingsAt('prompt');
  void nextTick(() => {
    window.dispatchEvent(new CustomEvent('kedai:settings-inline', { detail: 'quickReplies' }));
  });
}

// ===== slash 输入联想(阶段四 4c):/ 开头下拉补全命令 =====
const slashCommands = ref<api.SlashCommandMeta[]>([]);
const slashMenuOpen = ref(false);
const slashFiltered = ref<api.SlashCommandMeta[]>([]);
const slashIndex = ref(0);

/** 输入时按光标前单词更新联想菜单(仅当该词以 / 开头且有匹配时打开) */
function updateSlashMenu(): void {
  const cursor = textareaRef.value?.selectionStart ?? text.value.length;
  const word = wordBeforeCursor(text.value, cursor);
  if (word.startsWith('/')) {
    const filtered = filterCommands(word.slice(1), slashCommands.value);
    if (filtered.length) {
      slashFiltered.value = filtered;
      slashIndex.value = 0;
      slashMenuOpen.value = true;
      return;
    }
  }
  slashMenuOpen.value = false;
}

function closeSlashMenu(): void {
  slashMenuOpen.value = false;
}

/** 补全:用 /命令名 替换光标前单词,光标移到补全后 */
function applySlash(name: string): void {
  const cursor = textareaRef.value?.selectionStart ?? text.value.length;
  const prefix = text.value.slice(0, cursor).replace(/(\S+)$/, '');
  const tail = text.value.slice(cursor);
  text.value = `${prefix}/${name}${tail}`;
  slashMenuOpen.value = false;
  requestAnimationFrame(() => {
    const el = textareaRef.value;
    if (el) {
      el.focus();
      const pos = prefix.length + name.length + 1;
      el.setSelectionRange(pos, pos);
    }
  });
}

onMounted(() => {
  void nextTick(autoGrow);
  // 联想数据与快速回复列表:加载失败静默(输入功能不受影响)
  void api.listSlashCommands().then((cmds) => (slashCommands.value = cmds)).catch(() => {});
  void store.loadQuickReplies().catch(() => {});
  syncQuickAutoSend();
  // 窄屏占位语:监听断点变化(桌面缩窗/手机横竖屏切换都可跟随)
  if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
    narrowMq = window.matchMedia('(max-width: 767px)');
    syncNarrow();
    narrowMq.addEventListener('change', syncNarrow);
  }
  if (typeof document !== 'undefined') {
    document.addEventListener('pointerdown', onDocPointerDown);
    document.addEventListener('keydown', onDocKeydown);
  }
  if (typeof window !== 'undefined') {
    window.addEventListener('kedai:back', onAndroidBack);
    window.addEventListener('kedai:close-local-modals', onCloseLocalModals);
  }
});

onUnmounted(() => {
  // 卸载时回收未发送附件的预览 URL(视觉能力包 D2 的 blob 泄漏收口)
  releasePreviews([...previewUrls.keys()]);
  narrowMq?.removeEventListener('change', syncNarrow);
  narrowMq = null;
  if (typeof document !== 'undefined') {
    document.removeEventListener('pointerdown', onDocPointerDown);
    document.removeEventListener('keydown', onDocKeydown);
  }
  if (typeof window !== 'undefined') {
    window.removeEventListener('kedai:back', onAndroidBack);
    window.removeEventListener('kedai:close-local-modals', onCloseLocalModals);
  }
});

/** 模型切换 */
const switchingModel = ref(false);
async function onModelSelect(value: string): Promise<void> {
  if (!value || value === model.value) return;
  switchingModel.value = true;
  try {
    await store.switchModel(value);
  } catch (err) {
    showToast(`切换模型失败：${(err as Error).message}`, 'error');
  } finally {
    switchingModel.value = false;
  }
}
</script>

<template>
  <footer ref="composerRootRef" class="sv-inputbar">
    <!-- Phase 4.1 群聊点将条（仅当前会话为群聊时渲染，单人会话零占位） -->
    <GroupChatBar v-if="currentSessionId" />

    <!-- 附件预览条 -->
    <div v-if="attachments.length" class="sv-attach-bar">
      <div v-for="(f, i) in attachments" :key="i" class="sv-attach-chip">
        <img v-if="getFilePreview(f)" :src="getFilePreview(f)!" alt="" />
        <span class="name">{{ f.name }}</span>
        <button class="remove" title="移除" @click="removeAttachment(i)">✕</button>
      </div>
    </div>

    <!-- Android 不传 accept，防止 Tauri WebView 只取 image/* 把 txt/md/json 灰掉 -->
    <input
      ref="fileInput"
      type="file"
      multiple
      :accept="isAndroid ? undefined : 'image/*,.txt,.md,.json,.js,.ts,.py,.html,.css,.pdf,.doc,.docx'"
      class="hidden"
      @change="onFilePicked"
    />

    <!-- 可自定义快捷栏（默认关闭；支持常驻横滑或折叠按需弹出） -->
    <QuickBar
      v-if="quickBar.config.value.enabled"
      :expanded="quickBarExpanded"
      @close="quickBarExpanded = false"
      @fill-prompt="onQuickBarPrompt"
    />

    <!-- 手机端 `+` 折叠功能面板：把低频的模型/模式/思考强度/快捷回复/附件统一收拢，日常聊卡零打扰 -->
    <Transition name="sv-pop">
      <div v-if="narrowViewport && mobileDrawerOpen" class="sv-mobile-composer-drawer" role="region" aria-label="更多输入选项">
        <div class="sv-mcd-actions">
          <button type="button" class="sv-mcd-action-btn" @click="pickFileFromMobileDrawer">
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M21.44 11.05l-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48" />
            </svg>
            <span>图片 / 文件</span>
          </button>
          <button
            type="button"
            class="sv-mcd-action-btn"
            :class="{ active: mobileQrOpen }"
            :aria-expanded="mobileQrOpen"
            @click="toggleMobileQr"
          >
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
            </svg>
            <span>快捷回复</span>
            <span v-if="enabledQuickReplies.length" class="sv-mcd-badge sv-tnum">{{ enabledQuickReplies.length }}</span>
          </button>
        </div>

        <div v-if="mobileQrOpen" class="sv-mcd-qr-panel">
          <div class="sv-mcd-qr-head">
            <label class="sv-mcd-qr-auto">
              <input type="checkbox" :checked="quickAutoSend" @change="toggleQuickAutoSend" />
              <span>点击直发</span>
            </label>
            <button type="button" class="sv-btn ghost sv-btn-sm sv-mcd-qr-manage" @click="openQuickRepliesManager">
              管理…
            </button>
          </div>
          <div v-if="enabledQuickReplies.length" class="sv-mcd-qr-list">
            <button
              v-for="r in enabledQuickReplies"
              :key="r.id"
              type="button"
              class="sv-mcd-qr-item"
              @click="fillQuickReply(r)"
            >
              <b>{{ r.label || r.name }}</b>
              <span>{{ r.content }}</span>
            </button>
          </div>
          <div v-else class="sv-mcd-qr-empty">
            暂无启用的快捷回复，点右上角「管理…」可一键添加常用词
          </div>
        </div>

        <div class="sv-mcd-row sv-mcd-model">
          <span class="sv-mcd-label">模型</span>
          <ModelPicker
            :model-value="model"
            :models="models"
            :disabled="switchingModel"
            :narrow="true"
            :form-field="true"
            @select="onModelSelect"
          />
        </div>

        <div class="sv-mcd-row">
          <span class="sv-mcd-label">模式</span>
          <div class="sv-mcd-seg sv-mcd-seg-4" role="radiogroup" aria-label="生成模式">
            <button
              v-for="m in MODES"
              :key="m.key"
              type="button"
              class="sv-mcd-chip"
              :class="{ active: agentMode === m.key }"
              role="radio"
              :aria-checked="agentMode === m.key"
              :title="m.title"
              @click="store.setAgentMode(m.key)"
            >
              {{ m.label }}
            </button>
          </div>
        </div>

        <div v-if="agentMode === 'agent' || agentMode === 'custom'" class="sv-mcd-row">
          <span class="sv-mcd-label">工具权限</span>
          <div class="sv-mcd-seg sv-mcd-seg-3" role="radiogroup" aria-label="工具权限">
            <button
              v-for="a in AUTH_MODES"
              :key="a.key"
              type="button"
              class="sv-mcd-chip"
              :class="{ active: authorizationMode === a.key }"
              role="radio"
              :aria-checked="authorizationMode === a.key"
              :title="a.title"
              @click="store.setAuthorizationMode(a.key)"
            >
              {{ a.label }}
            </button>
          </div>
        </div>

        <div class="sv-mcd-row">
          <span class="sv-mcd-label">思考强度</span>
          <div class="sv-mcd-seg sv-mcd-seg-4" role="radiogroup" aria-label="思考强度">
            <button
              v-for="opt in REASONING_OPTIONS"
              :key="opt.key"
              type="button"
              class="sv-mcd-chip"
              :class="{ active: reasoningEffort === opt.key, warn: antiTruncHint && reasoningEffort === opt.key }"
              role="radio"
              :aria-checked="reasoningEffort === opt.key"
              @click="store.setReasoningEffort(opt.key)"
            >
              {{ opt.label }}
            </button>
          </div>
        </div>

        <div class="sv-mcd-row">
          <span class="sv-mcd-label">快捷栏</span>
          <div class="sv-mcd-qbar-ops">
            <button
              type="button"
              class="sv-mcd-qbar-btn"
              :class="{ active: quickBar.config.value.enabled }"
              @click="quickBar.setEnabled(!quickBar.config.value.enabled)"
            >
              {{ quickBar.config.value.enabled ? '已启用' : '未启用' }}
            </button>
            <button type="button" class="sv-mcd-qbar-btn" @click="onOpenQuickBarManagerFromDrawer">
              自定义按钮…
            </button>
          </div>
        </div>
      </div>
    </Transition>

    <!-- 一体化输入卡：桌面端保持双层输入+工具栏；手机端收成单行 [ ＋ ][ 输入框 ][ 发送/停止 ] -->
    <div class="sv-composer-card" :class="{ 'is-mobile-slim': narrowViewport }">
    <!-- 输入框 -->
    <div class="sv-inputbox" :class="{ 'sv-mobile-slim-row': narrowViewport }" @dragover.prevent @drop.prevent="onDropFiles">
      <button
        v-if="narrowViewport"
        type="button"
        class="sv-mobile-plus-btn"
        :class="{ open: mobileDrawerOpen }"
        :aria-expanded="mobileDrawerOpen"
        aria-label="展开更多输入选项"
        title="模型、模式、思考强度、快捷回复与附件"
        @click="toggleMobileDrawer"
      >
        <svg viewBox="0 0 24 24" width="19" height="19" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
          <path d="M12 5v14M5 12h14" />
        </svg>
        <span v-if="hasMobileComposerTweaks && !mobileDrawerOpen" class="sv-mobile-plus-dot" aria-hidden="true" />
      </button>

      <textarea
        ref="textareaRef"
        v-model="text"
        :rows="narrowViewport ? 1 : 2"
        :placeholder="composerPlaceholder"
        @focus="narrowViewport && (closeMobileDrawer(), quickBarExpanded = false)"
        @input="updateSlashMenu"
        @blur="closeSlashMenu"
        @compositionstart="composing = true"
        @compositionend="composing = false"
        @paste="onPaste"
        @keydown="onKeydown"
      />

      <!-- 手机端行内发送/停止键（启用折叠式快捷栏时紧邻发送键放一枚清爽小开关） -->
      <template v-if="narrowViewport">
        <button
          v-if="showCollapsibleQuickBarTrigger"
          type="button"
          class="sv-mobile-qbar-btn"
          :class="{ open: quickBarExpanded }"
          :aria-expanded="quickBarExpanded"
          aria-label="展开快捷栏"
          title="展开 / 收起自定义快捷栏"
          @click="toggleQuickBarPanel"
        >
          <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <rect x="3" y="3" width="7" height="18" rx="1.8" />
            <rect x="14" y="3" width="7" height="7" rx="1.8" />
            <rect x="14" y="14" width="7" height="7" rx="1.8" />
          </svg>
        </button>
        <button
          v-if="generating"
          type="button"
          class="sv-btn-send sv-btn-send-inline stop"
          :disabled="stopping"
          :title="stopping ? '正在停止…' : '停止生成'"
          :aria-label="stopping ? '正在停止' : '停止生成'"
          @click="store.stop()"
        >
          <svg v-if="stopping" viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
            <circle cx="12" cy="12" r="5" opacity="0.45" />
          </svg>
          <svg v-else viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
            <rect x="6" y="6" width="12" height="12" />
          </svg>
        </button>
        <button
          v-else
          type="button"
          class="sv-btn-send sv-btn-send-inline"
          :disabled="sending || (!text.trim() && !attachments.length) || !currentCharacterId"
          :title="sending ? '正在发送…' : '发送'"
          :aria-label="sending ? '正在发送' : '发送'"
          @click="send()"
        >
          <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
            <polygon points="5,3 19,12 5,21 5,3" />
          </svg>
        </button>
      </template>

      <!-- slash 命令联想下拉(向上弹出) -->
      <Transition name="sv-pop">
      <div
        v-if="slashMenuOpen && slashFiltered.length"
        class="sv-slash-menu sv-popover"
      >
        <button
          v-for="(c, i) in slashFiltered"
          :key="c.name"
          class="sv-slash-item"
          :class="{ active: i === slashIndex }"
          title="Enter/Tab 补全,↑↓ 选择,Esc 关闭"
          @mousedown.prevent="applySlash(c.name)"
        >
          <b>/{{ c.name }}</b>
          <span class="sv-slash-desc">{{ c.description }}</span>
        </button>
      </div>
      </Transition>
    </div>

    <!-- 桌面端底部工具栏（手机端已收纳进 `+` 折叠抽屉） -->
    <div v-if="!narrowViewport" class="sv-input-toolbar">
      <div ref="modeSegRef" class="sv-mode" :class="{ 'has-thumb': modeHasThumb }">
        <span class="sv-seg-thumb" :style="modeThumbStyle" aria-hidden="true" />
        <button
          v-for="(m, i) in MODES"
          :key="m.key"
          :class="{ active: agentMode === m.key }"
          :title="m.title"
          @click="store.setAgentMode(m.key)"
        >
          <span class="sv-mode-idx">{{ (i + 1).toString().padStart(2, '0') }}</span>{{ m.label }}
        </button>
      </div>

      <!-- 文件工具权限(三档;P1-4 仅 AGENT/CUSTOM 模式展示，与顶栏「JS 授权」去歧义) -->
      <div v-if="agentMode === 'agent' || agentMode === 'custom'" class="sv-auth-mode">
        <span class="sv-auth-mode-label">工具权限</span>
        <div ref="authSegRef" class="sv-auth-toggle" :class="{ 'has-thumb': authHasThumb }">
          <span class="sv-seg-thumb" :style="authThumbStyle" aria-hidden="true" />
          <button
            v-for="m in AUTH_MODES"
            :key="m.key"
            :class="{ active: authorizationMode === m.key }"
            :title="m.title"
            @click="store.setAuthorizationMode(m.key)"
          >
            {{ m.label }}
          </button>
        </div>
      </div>

      <!-- 自定义模型选择（桌面向上平滑弹层 + 搜索，移动端现代底部 Sheet） -->
      <ModelPicker
        :model-value="model"
        :models="models"
        :disabled="switchingModel"
        :narrow="narrowViewport"
        @select="onModelSelect"
      />

      <!-- 思考强度 + 快捷回复 + 附件 + 发送/停止键（统一归组避免 AGENT 换行出现大空洞；移除常驻音频键，音频收进顶栏 ⋯ 菜单） -->
      <div class="sv-composer-actions">
        <button
          type="button"
          class="sv-think-pill"
          :class="{ active: reasoningEffort !== 'auto', warn: antiTruncHint }"
          :title="antiTruncHint
            ? `思考强度：${REASONING_LABELS[reasoningEffort]}（点击切换；当前使用抗截断前缀模型，请关闭预设内置抗截断防 499/502 冲突）`
            : `思考强度：${REASONING_LABELS[reasoningEffort]}（点击循环切换默认/低/中/高；≤60K 推荐中/高，80K+ 或长剧情推荐低）`"
          @click="store.cycleReasoningEffort()"
        >
          {{ `思考：${REASONING_LABELS[reasoningEffort]}` }}
        </button>

        <div ref="quickWrapRef" class="sv-rel">
          <button class="sv-btn-attach" aria-label="快速回复" :title="quickAutoSend ? '快速回复:点击条目直接发送' : '快速回复:点击条目填入输入框'" @click="toggleQuickMenu">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
              <path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z" />
            </svg>
            <span class="sv-btn-label">回复</span>
          </button>
          <!-- 快速回复下拉(向上弹出) -->
          <Transition name="sv-pop">
          <div
            v-if="quickMenuOpen"
            class="sv-slash-menu sv-popover sv-popover-right"
            @mousedown.stop.prevent
          >
            <div class="flex items-center justify-between gap-2 px-2 py-1.5" style="border-bottom: 1px solid var(--sv-line); font-size: 11px">
              <label style="display: flex; align-items: center; gap: 5px; cursor: pointer; color: var(--sv-ink-dim)">
                <input type="checkbox" :checked="quickAutoSend" @change="toggleQuickAutoSend" />
                <span>点击直发</span>
              </label>
              <button type="button" class="sv-btn ghost sv-btn-sm" style="padding: 1px 6px; font-size: 11px" @mousedown.prevent="openQuickRepliesManager">
                管理…
              </button>
            </div>
            <button
              v-for="r in enabledQuickReplies"
              :key="r.id"
              class="sv-slash-item"
              :title="quickAutoSend ? '点击直接发送' : '点击填入输入框'"
              @mousedown.prevent="fillQuickReply(r)"
            >
              <b>{{ r.label || r.name }}</b>
              <span class="sv-slash-desc">{{ r.content }}</span>
            </button>
            <div v-if="enabledQuickReplies.length === 0" class="sv-slash-empty">
              <span>暂无启用的快速回复，点右上角「管理…」可一键添加常用词</span>
            </div>
          </div>
          </Transition>
        </div>

        <!-- 选择文件按钮 -->
        <button class="sv-btn-attach" aria-label="选择文件" title="选择文件发送给模型" @click="fileInput?.click()">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path d="M21.44 11.05l-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48" />
          </svg>
          <span class="sv-btn-label">附件</span>
        </button>

        <!-- 桌面端自定义快捷栏入口（常驻显眼胶囊：未开时点击一键启用并展开，折叠态点击展合，常驻态点击直达按钮管理） -->
        <button
          type="button"
          class="sv-btn-attach sv-btn-qbar-desktop"
          :class="{
            'is-qbar-enabled': quickBar.config.value.enabled,
            'is-qbar-pinned': quickBar.config.value.enabled && quickBar.config.value.displayMode === 'always',
            'is-qbar-open': quickBarExpanded,
          }"
          :aria-expanded="quickBar.config.value.displayMode === 'collapsible' ? quickBarExpanded : undefined"
          aria-label="自定义快捷栏"
          :title="quickBarDesktopTitle"
          @click="onDesktopQuickBarClick"
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <rect x="3" y="3" width="7" height="18" rx="1.8" />
            <rect x="14" y="3" width="7" height="7" rx="1.8" />
            <rect x="14" y="14" width="7" height="7" rx="1.8" />
          </svg>
          <span class="sv-btn-label">快捷栏</span>
          <span v-if="quickBarDesktopBadge > 0" class="sv-qbar-trigger-count sv-tnum">{{ quickBarDesktopBadge }}</span>
        </button>

        <!-- 停止 / 发送(SENDFIX-2:「停止中」为等服务端收尾的过渡态,期间不可发送) -->
        <button
          v-if="generating"
          class="sv-btn-send sv-btn-send-inline stop"
          :disabled="stopping"
          :title="stopping ? '正在停止…' : '停止生成'"
          :aria-label="stopping ? '正在停止' : '停止生成'"
          @click="store.stop()"
        >
          <svg v-if="stopping" viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
            <circle cx="12" cy="12" r="5" opacity="0.45" />
          </svg>
          <svg v-else viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
            <rect x="6" y="6" width="12" height="12" />
          </svg>
        </button>
        <button
          v-else
          class="sv-btn-send sv-btn-send-inline"
          :disabled="sending || (!text.trim() && !attachments.length) || !currentCharacterId"
          :title="sending ? '正在发送…' : '发送'"
          :aria-label="sending ? '正在发送' : '发送'"
          @click="send()"
        >
          <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor" aria-hidden="true">
            <polygon points="5,3 19,12 5,21 5,3" />
          </svg>
        </button>
      </div>
    </div>
    </div>
  </footer>
</template>

<style scoped>
.sv-composer-actions { display: flex; align-items: center; gap: var(--space-1-5); flex: none; margin-left: auto; }
.sv-mode, .sv-auth-toggle { position: relative; }
.sv-mode button, .sv-auth-toggle button { position: relative; z-index: 1; }
.sv-mode.has-thumb button.active,
.sv-auth-toggle.has-thumb button.active { background: transparent; box-shadow: none; }
/* 桌面工具栏：统一控件高度 32px，框线退后，只有选中态承担强调。 */
@media (min-width: 768px) {
  .sv-mode, .sv-auth-toggle { border-width: var(--bw-thin); box-shadow: none; }
  .sv-mode button, .sv-auth-toggle button { min-height: 28px; height: 28px; padding-top: 0; padding-bottom: 0; }
  .sv-mode button:not(.active), .sv-auth-toggle button:not(.active) { background: transparent; }
  .sv-mode-idx { display: none; }
  .sv-composer-actions .sv-btn-attach { height: 32px; min-height: 32px; border-color: var(--sv-line-strong); box-shadow: none; }
  .sv-composer-actions .sv-btn-qbar-desktop {
    gap: 5px;
    padding: 0 10px;
    border-color: var(--sv-pink-medium);
    background: var(--sv-pink-light);
    color: var(--sv-pink-deep);
    font-weight: 700;
  }
  .sv-composer-actions .sv-btn-qbar-desktop:hover {
    border-color: var(--sv-pink-deep);
    background: var(--sv-pink-light);
    filter: brightness(0.97);
  }
  .sv-composer-actions .sv-btn-qbar-desktop.is-qbar-open,
  .sv-composer-actions .sv-btn-qbar-desktop.is-qbar-pinned {
    border-color: var(--sv-pink-deep);
    background: var(--sv-pink-deep);
    color: var(--sv-accent-fg, #fff);
  }
  .sv-composer-actions .sv-btn-qbar-desktop.is-qbar-open .sv-qbar-trigger-count,
  .sv-composer-actions .sv-btn-qbar-desktop.is-qbar-pinned .sv-qbar-trigger-count {
    background: rgba(255, 255, 255, 0.22);
    color: var(--sv-accent-fg, #fff);
  }
  .sv-qbar-trigger-count {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 17px;
    height: 17px;
    padding: 0 4px;
    border-radius: 999px;
    background: var(--sv-white);
    color: var(--sv-pink-deep);
    font-size: 10.5px;
    font-weight: 800;
    line-height: 1;
  }
  .sv-composer-actions .sv-think-pill { height: 32px; }
  .sv-input-toolbar :deep(.sv-mp-trigger) { height: 32px; min-height: 32px; }
}
/* ===== 一体化输入卡：消除双层叠罗汉 + 清理旧聚焦红线与悬停纯黑残留 ===== */
.sv-composer-card {
  border: 1px solid var(--sv-line-strong);
  border-radius: var(--radius);
  background: var(--sv-white);
  box-shadow: var(--shadow-card);
  transition: border-color var(--dur-fast) var(--ease-standard), box-shadow var(--dur-fast) var(--ease-standard);
}
.sv-composer-card:focus-within {
  border-color: var(--sv-pink-deep);
  box-shadow: var(--shadow-pink-strong);
}
.sv-inputbox {
  align-items: flex-end;
  gap: var(--space-2);
  position: relative;
}
.sv-inputbox textarea {
  border: 0;
  background: transparent;
  line-height: var(--lh-ui);
  padding: var(--space-3) var(--space-3-5) var(--space-1-5);
  box-shadow: none;
}
.sv-inputbox textarea:focus,
.sv-inputbox textarea:focus-visible {
  border: 0;
  box-shadow: none;
  outline: none;
}
.sv-inputbox textarea::placeholder {
  color: var(--sv-ink-faint);
}
.sv-composer-card .sv-input-toolbar {
  padding: var(--space-1-5) var(--space-2-5) var(--space-2);
  border-top: 1px solid var(--sv-line);
}
.sv-btn-send-inline {
  width: 34px;
  min-width: 34px;
  height: 32px;
  padding: 0;
  border-radius: var(--radius);
}
/* 发送键：统一随主题主色，悬停仅提亮微抬，不再闪回纯黑 */
.sv-btn-send {
  box-shadow: var(--shadow-sm);
  transition: transform var(--dur-fast) var(--ease-standard),
    box-shadow var(--dur-fast) var(--ease-standard),
    filter var(--dur-fast) var(--ease-standard);
}
.sv-btn-send:hover:not(:disabled) {
  background: var(--sv-pink-dark);
  border-color: var(--sv-pink-dark);
  box-shadow: var(--shadow-hover);
  transform: translate(-2px, -2px);
}
.sv-btn-send:active:not(:disabled) {
  box-shadow: var(--shadow-press);
  transform: translate(2px, 2px);
}

/* 模型选择样式已随自定义 ModelPicker.vue 独立封装（彻底移除原生 <select>） */

/* 窄屏(<768px)单行极简输入条 + `+` 折叠抽屉：
   1) 常态仅保留 [ ＋ ] [ 输入框 ] [ 发送/停止 ] 单行圆润胶囊，彻底释放酒馆正文阅读视野；
   2) 低频的模型/模式/工具权限/思考强度/快捷回复/附件统一收拢进可随时展开的 `+` 卡片抽屉。 */
@media (max-width: 767px) {
  .sv-inputbar {
    position: relative;
    padding: 6px var(--space-2-5) 8px;
    border: 0;
    border-top: 1px solid var(--sv-line);
    background: var(--sv-surface);
  }
  .sv-composer-card.is-mobile-slim {
    border-radius: 22px;
    box-shadow: none;
  }
  .sv-inputbox.sv-mobile-slim-row {
    display: flex;
    align-items: flex-end;
    gap: 6px;
    position: relative;
    padding: 4px 5px 4px 5px;
  }
  .sv-inputbox textarea {
    display: block;
    flex: 1;
    min-width: 0;
    width: 100%;
    box-sizing: border-box;
    min-height: 36px;
    padding: 6px 4px;
    border: 0;
    background: transparent;
    font-size: 16px;
    line-height: 24px;
    overflow-y: hidden;
    scrollbar-width: none;
  }
  .sv-inputbox textarea::-webkit-scrollbar {
    display: none;
  }
  .sv-inputbox textarea:focus,
  .sv-inputbox textarea:focus-visible {
    border: 0;
    box-shadow: none;
    outline: none;
  }
  .sv-mobile-plus-btn {
    position: relative;
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 34px;
    height: 34px;
    margin-bottom: 1px;
    border: 0;
    border-radius: 999px;
    background: var(--sv-surface);
    color: var(--sv-ink-soft);
    cursor: pointer;
    transition: background var(--dur-fast) var(--ease-standard), color var(--dur-fast) var(--ease-standard);
  }
  .sv-mobile-plus-btn svg {
    transition: transform var(--dur-fast) var(--ease-standard);
  }
  .sv-mobile-plus-btn.open {
    background: var(--sv-pink-light);
    color: var(--sv-pink-deep);
  }
  .sv-mobile-plus-btn.open svg {
    transform: rotate(45deg);
  }
  .sv-mobile-plus-dot {
    position: absolute;
    top: 5px;
    right: 5px;
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: var(--sv-pink-deep);
  }
  .sv-btn-send {
    position: static;
    flex: none;
    width: 34px;
    min-width: 34px;
    height: 34px;
    min-height: 34px;
    margin-bottom: 1px;
    padding: 0;
    border: 1px solid var(--sv-pink-deep);
    border-radius: 999px;
    background: var(--sv-pink-deep);
    color: var(--sv-accent-fg);
    box-shadow: none;
  }
  .sv-btn-send:disabled {
    background: var(--sv-surface);
    border-color: var(--sv-line-strong);
    color: var(--sv-ink-faint);
  }

  /* `+` 折叠抽屉面板 */
  .sv-mobile-composer-drawer {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-bottom: 8px;
    padding: 12px;
    border: 1px solid var(--sv-line-strong);
    border-radius: 16px;
    background: var(--sv-white);
    box-shadow: var(--shadow-lg);
  }
  .sv-mcd-actions {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }
  .sv-mcd-action-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-height: 38px;
    padding: 0 10px;
    border: 1px solid var(--sv-line-strong);
    border-radius: 12px;
    background: var(--sv-surface);
    color: var(--sv-ink);
    font-size: var(--text-xs);
    font-weight: 600;
    cursor: pointer;
  }
  .sv-mcd-action-btn.active {
    border-color: var(--sv-pink-deep);
    background: var(--sv-pink-light);
    color: var(--sv-pink-deep);
  }
  .sv-mcd-badge {
    padding: 0 6px;
    border-radius: 999px;
    background: var(--sv-pink-deep);
    color: var(--sv-accent-fg);
    font-size: 10px;
    line-height: 16px;
  }
  .sv-mcd-qr-panel {
    border: 1px solid var(--sv-line);
    border-radius: 12px;
    background: var(--sv-surface);
    overflow: hidden;
  }
  .sv-mcd-qr-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 10px;
    border-bottom: 1px solid var(--sv-line);
    font-size: 11px;
  }
  .sv-mcd-qr-auto {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--sv-ink-dim);
    cursor: pointer;
  }
  .sv-mcd-qr-manage {
    padding: 2px 8px;
    font-size: 11px;
  }
  .sv-mcd-qr-list {
    display: flex;
    flex-direction: column;
    max-height: 148px;
    overflow-y: auto;
  }
  .sv-mcd-qr-item {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    width: 100%;
    padding: 8px 10px;
    border: 0;
    border-bottom: 1px solid var(--sv-line);
    background: transparent;
    color: var(--sv-ink);
    text-align: left;
    cursor: pointer;
  }
  .sv-mcd-qr-item:last-child { border-bottom: 0; }
  .sv-mcd-qr-item:active { background: var(--sv-pink-light); }
  .sv-mcd-qr-item b { font-size: var(--text-xs); font-weight: 700; }
  .sv-mcd-qr-item span {
    font-size: 11px;
    color: var(--sv-ink-faint);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }
  .sv-mcd-qr-empty {
    padding: 12px 10px;
    font-size: 11px;
    color: var(--sv-ink-faint);
    text-align: center;
  }
  .sv-mcd-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .sv-mcd-label {
    flex: none;
    width: 52px;
    font-size: 11px;
    font-weight: 700;
    color: var(--sv-ink-faint);
  }
  .sv-mcd-model :deep(.sv-mp-wrap) {
    flex: 1;
    min-width: 0;
  }
  .sv-mcd-model :deep(.sv-mp-trigger) {
    width: 100%;
    height: 34px;
    min-height: 34px;
    border: 1px solid var(--sv-line-strong);
    border-radius: 10px;
    background: var(--sv-surface);
    padding: 0 10px;
    font-size: var(--text-xs);
  }
  .sv-mcd-seg {
    flex: 1;
    min-width: 0;
    display: grid;
    gap: 4px;
    padding: 3px;
    border: 1px solid var(--sv-line);
    border-radius: 10px;
    background: var(--sv-surface);
  }
  .sv-mcd-seg-4 { grid-template-columns: repeat(4, minmax(0, 1fr)); }
  .sv-mcd-seg-3 { grid-template-columns: repeat(3, minmax(0, 1fr)); }
  .sv-mcd-chip {
    min-height: 28px;
    padding: 0 4px;
    border: 0;
    border-radius: 7px;
    background: transparent;
    color: var(--sv-ink-soft);
    font-size: 11px;
    font-weight: 700;
    cursor: pointer;
    white-space: nowrap;
  }
  .sv-mcd-chip.active {
    background: var(--sv-pink-deep);
    color: var(--sv-accent-fg);
  }
  .sv-mcd-chip.warn {
    outline: 1px dashed var(--sv-pink-deep);
  }
  .sv-mcd-qbar-ops {
    flex: 1;
    min-width: 0;
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
  }
  .sv-mcd-qbar-btn {
    min-height: 32px;
    padding: 0 8px;
    border: 1px solid var(--sv-line-strong);
    border-radius: 10px;
    background: var(--sv-surface);
    color: var(--sv-ink-soft);
    font-size: 11px;
    font-weight: 700;
    cursor: pointer;
    white-space: nowrap;
  }
  .sv-mcd-qbar-btn.active {
    border-color: var(--sv-pink-deep);
    background: var(--sv-pink-light);
    color: var(--sv-pink-deep);
  }
  .sv-mobile-qbar-btn {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 34px;
    height: 34px;
    margin-bottom: 1px;
    border: 0;
    border-radius: 999px;
    background: transparent;
    color: var(--sv-ink-soft);
    cursor: pointer;
  }
  .sv-mobile-qbar-btn.open {
    background: var(--sv-pink-light);
    color: var(--sv-pink-deep);
  }
}
.sv-btn-attach.is-qbar-open {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
}
.sv-think-pill {
  flex: none;
  height: 30px;
  padding: 0 var(--space-2);
  border: var(--bw-thin) solid var(--sv-line-strong);
  border-radius: 999px;
  background: var(--sv-bg);
  color: var(--sv-ink-soft);
  font-size: var(--text-2xs);
  font-weight: 700;
  white-space: nowrap;
  cursor: pointer;
}
.sv-think-pill:hover {
  border-color: var(--sv-pink-deep);
  color: var(--sv-ink);
}
.sv-think-pill.active {
  border-color: var(--sv-pink-deep);
  background: var(--sv-pink-light);
  color: var(--sv-pink-deep);
}
.sv-think-pill.warn {
  border-style: dashed;
}
</style>
