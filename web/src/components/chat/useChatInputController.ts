import { ref, computed, onMounted, onUnmounted, watch, nextTick } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../../store';
import * as api from '../../api';
import type { AgentMode } from '../../api';
import { filterCommands, wordBeforeCursor } from '../slashSuggest';
import { useComposerDraftsStore } from '../../stores/composerDrafts';
import { showToast } from '../../composables/useFeedback';
import { useImageGenStore } from '../../stores/imageGen';
import { parseImgSlashCommand } from '../../utils/imageTags';
import { useSlidingIndicator } from '../../composables/useSlidingIndicator';
import { useQuickBar } from '../../utils/quickBar';

export const REASONING_OPTIONS = [
  { key: 'auto' as const, label: '默认' },
  { key: 'low' as const, label: '低' },
  { key: 'medium' as const, label: '中' },
  { key: 'high' as const, label: '高' },
];

export const REASONING_LABELS: Record<'auto' | 'low' | 'medium' | 'high', string> = {
  auto: '默认',
  low: '低',
  medium: '中',
  high: '高',
};

/** 授权三档:严格(读/写/删都需授权)/ 宽松(读/写放行,删需授权)/ 放行(仅系统路径写删需授权) */
export const AUTH_MODES = [
  { key: 'strict' as const, label: '严格', title: '严格:读文件、写文件、删文件都需手动授权' },
  { key: 'loose' as const, label: '宽松', title: '宽松:读/写文件自动放行,删文件需授权' },
  { key: 'bypass' as const, label: '放行', title: '放行:仅写/删系统路径(如 C 盘)需授权,其余自动放行' },
];

/** 四档模式按钮(自定义模式需先在设置中启用执行流程) */
export const MODES: Array<{ key: AgentMode; label: string; shortDesc: string; title: string }> = [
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

const UNSUPPORTED_BINARY_EXT = /\.(?:pdf|docx?|xlsx?|pptx?|zip|rar|7z|exe|dll|bin)$/i;
const QUICK_AUTO_SEND_KEY = 'kedai.quick-reply-auto-send.v1';

export function isImage(file: File): boolean {
  return file.type.startsWith('image/');
}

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

export function useChatInputController() {
  const store = useAppStore();
  const {
    generating,
    stopping,
    currentCharacterId,
    currentSessionId,
    agentMode,
    authorizationMode,
    model,
    models,
    reasoningEffort,
    quickReplies,
  } = storeToRefs(store);

  const antiTruncHint = computed(() => (model.value ?? '').includes('抗截断'));
  const drafts = useComposerDraftsStore();
  const draft = computed(() => drafts.chatDraft(currentCharacterId.value, currentSessionId.value));
  const text = computed({
    get: () => draft.value.text,
    set: (value: string) => drafts.setChatText(draft.value, value),
  });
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
  watch(text, () => void nextTick(autoGrow));
  watch(narrowViewport, (isNarrow) => {
    if (!isNarrow) closeMobileDrawer();
    void nextTick(autoGrow);
  });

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
  function onPickAttachmentEvent(): void {
    fileInput.value?.click();
  }
  function onDocPointerDown(e: PointerEvent): void {
    const target = e.target as Node | null;
    if ((mobileDrawerOpen.value || quickBarExpanded.value) && target && !composerRootRef.value?.contains(target)) {
      const el = target instanceof Element ? target : null;
      if (el?.closest('.sv-mp-sheet, .sv-mp-backdrop, .sv-gs-sheet, .sv-gs-backdrop, .sv-gs-popover')) return;
      closeMobileDrawer();
      quickBarExpanded.value = false;
    }
  }
  function onDocKeydown(e: KeyboardEvent): void {
    if (e.key === 'Escape') {
      closeMobileDrawer();
      quickBarExpanded.value = false;
    }
  }
  function onAndroidBack(e: Event): void {
    if (!mobileDrawerOpen.value && !quickBarExpanded.value) return;
    e.preventDefault();
    closeMobileDrawer();
    quickBarExpanded.value = false;
  }
  function onCloseLocalModals(e: Event): void {
    if (!mobileDrawerOpen.value && !quickBarExpanded.value) return;
    closeMobileDrawer();
    quickBarExpanded.value = false;
    e.preventDefault();
  }

  /** 附件 */
  const attachments = computed(() => draft.value.attachments);
  const fileInput = ref<HTMLInputElement | null>(null);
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

  /** 附件预览 URL 缓存(2026-10-02 视觉能力包 D2 修 blob 泄漏):
   *  每附件缓存一个 URL,移除/发送/卸载时统一 revoke。 */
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

  watch(attachments, (files, previous) => releasePreviews(previous.filter((file) => !files.includes(file))));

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

  // ===== 快速回复(阶段四 4b):移动端抽屉直达，桌面端统一收拢至「快捷栏」 =====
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
  const enabledQuickReplies = computed(() => quickReplies.value.filter((r) => r.enabled && r.content.trim()));

  function fillQuickReply(r: api.QuickReplyRecord): void {
    const content = r.content.trim();
    if (!content) return;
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
    void api.listSlashCommands().then((cmds) => (slashCommands.value = cmds)).catch(() => {});
    void store.loadQuickReplies().catch(() => {});
    syncQuickAutoSend();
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
      window.addEventListener('kedai:pick-chat-attachment', onPickAttachmentEvent);
    }
  });

  onUnmounted(() => {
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
      window.removeEventListener('kedai:pick-chat-attachment', onPickAttachmentEvent);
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

  return {
    store,
    generating,
    stopping,
    currentCharacterId,
    currentSessionId,
    agentMode,
    authorizationMode,
    model,
    models,
    reasoningEffort,
    antiTruncHint,
    text,
    sending,
    textareaRef,
    narrowViewport,
    composerPlaceholder,
    composerRootRef,
    mobileDrawerOpen,
    mobileQrOpen,
    quickBar,
    quickBarExpanded,
    showCollapsibleQuickBarTrigger,
    quickBarDesktopBadge,
    quickBarDesktopTitle,
    hasMobileComposerTweaks,
    modeSegRef,
    authSegRef,
    modeHasThumb,
    modeThumbStyle,
    authHasThumb,
    authThumbStyle,
    closeMobileDrawer,
    toggleMobileDrawer,
    toggleQuickBarPanel,
    onDesktopQuickBarClick,
    onQuickBarPrompt,
    onOpenQuickBarManagerFromDrawer,
    toggleMobileQr,
    pickFileFromMobileDrawer,
    attachments,
    fileInput,
    composing,
    onFilePicked,
    onPaste,
    onDropFiles,
    removeAttachment,
    getFilePreview,
    send,
    onKeydown,
    quickAutoSend,
    toggleQuickAutoSend,
    enabledQuickReplies,
    fillQuickReply,
    openQuickRepliesManager,
    slashMenuOpen,
    slashFiltered,
    slashIndex,
    updateSlashMenu,
    closeSlashMenu,
    applySlash,
    switchingModel,
    onModelSelect,
  };
}
