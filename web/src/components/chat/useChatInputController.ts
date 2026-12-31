import { ref, computed, onMounted, onUnmounted, watch, nextTick } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../../store';
import * as api from '../../api';
import type { AgentMode } from '../../api';
import type { SlashExecResult } from '../../utils/tavernRuntimeTypes';
import { filterCommands, wordBeforeCursor } from '../slashSuggest';
import { useQuickReplyMode } from '../../composables/quickReplyMode';
import { useComposerDraftsStore } from '../../stores/composerDrafts';
import { showToast } from '../../composables/useFeedback';
import { useImageGenStore } from '../../stores/imageGen';
import { parseImgSlashCommand } from '../../utils/imageTags';
import type { ScriptPanelTarget } from '../../composables/useGlobalTavernScripts';
import { useCardScriptButtons } from '../../utils/cardScriptButtons';
import { availableShortcuts } from '../../composables/scriptShortcuts';
import { safeModeActive } from '../../composables/useSafeMode';
import { illustrated } from '../scene/reader';
import { syncDefaultScriptBar, useQuickBar } from '../../utils/quickBar';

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

export const MODES: Array<{ key: AgentMode; label: string; shortDesc: string; title: string }> = [
  { key: 'fast', label: '直接回复', shortDesc: '根据当前对话直接生成回复。', title: '直接生成回复' },
  { key: 'deep', label: '润色回复', shortDesc: '先起草，再检查和润色正文。', title: '检查并润色回复' },
  {
    key: 'agent',
    label: '酒馆工具',
    shortDesc: '按需使用记忆、变量和世界书。需要确认的操作会单独询问。',
    title: '使用酒馆内的工具辅助创作',
  },
];

const UNSUPPORTED_BINARY_EXT = /\.(?:pdf|docx?|xlsx?|pptx?|zip|rar|7z|exe|dll|bin)$/i;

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

export function useChatInputController(
  panels: () => ScriptPanelTarget[] = () => [],
  options: {
    autoGrow?: boolean;
    restoring?: () => boolean | undefined;
    startSlash?: () => ((result: SlashExecResult) => boolean) | undefined;
  } = {},
) {
  const store = useAppStore();
  const {
    generating,
    stopping,
    currentCharacterId,
    currentSessionId,
    agentMode,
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
    // 阅读页在测量装饰避让时统一设置高度，不能再按独立输入框的上限覆盖。
    if (options.autoGrow === false) return;
    const el = textareaRef.value;
    if (!el) return;
    if (illustrated.value && !text.value) {
      el.style.height = '';
      el.style.overflowY = 'hidden';
      return;
    }
    el.style.height = 'auto';
    const nextH = Math.min(el.scrollHeight, 160);
    el.style.height = `${nextH}px`;
    el.style.overflowY = el.scrollHeight > 160 ? 'auto' : 'hidden';
  }
  watch([text, illustrated], () => void nextTick(autoGrow));
  watch(narrowViewport, () => void nextTick(autoGrow));

  const restoring = computed(() => store.chatUnavailable || store.loadingHistory || !!options.restoring?.());
  const quickBar = useQuickBar();
  const scriptButtons = useCardScriptButtons();
  const scriptShortcuts = computed(() => quickBar.config.value.includeCardScripts && !restoring.value
    ? availableShortcuts(panels(), scriptButtons.value, store.currentScriptAuthorized, safeModeActive.value)
    : []);
  const shortcutCount = computed(() => scriptShortcuts.value.length);
  watch([() => shortcutCount.value + quickBar.runtimeActions.value.length, illustrated], ([count, scene]) => {
    syncDefaultScriptBar(count > 0, scene);
  }, { immediate: true });
  onUnmounted(() => syncDefaultScriptBar(false));

  function blockDuringRestore() {
    if (!restoring.value) return false;
    showToast(store.chatLoadFailure ? '会话未加载成功，请重试后再发送' : '正在恢复会话，请稍后再发送', 'info');
    return true;
  }
  function onQuickBarPrompt(payload: string, autoSend: boolean): void {
    const content = payload.trim();
    if (!content) return;
    if (autoSend) {
      if (blockDuringRestore()) return;
      if (generating.value || draft.value.sending) {
        showToast('正在生成或发送，请稍后再直发', 'info');
        return;
      }
      // 快捷操作只允许既有的生图确认流程。其他命令需本人在输入框编辑。
      if (isCommand(content) && !parseImgSlashCommand(content)) {
        if (!text.value && !draft.value.attachments.length) text.value = content;
        showCommandError('快捷栏不会自动执行命令。请在输入框手动输入后再发送。');
        return;
      }
      // 直发与已有草稿隔离。空输入仍走普通发送，拒收时保留快捷内容。
      if (text.value || draft.value.attachments.length) {
        void send(content, true);
        return;
      }
      text.value = content;
      void send(undefined, true);
      return;
    }
    text.value = text.value.trim() ? `${text.value}\n\n${content}` : content;
    textareaRef.value?.focus();
  }
  function onPickAttachmentEvent(): void {
    fileInput.value?.click();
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

  const slashReply = ref<{ text: string; error: boolean }>();
  function closeSlashReply(): void { slashReply.value = undefined; }
  function showCommandError(message: string): void {
    closeSlashMenu();
    slashReply.value = { text: message, error: true };
  }
  function isCommand(value: string): boolean { return value.startsWith('/') && !value.startsWith('//'); }

  let entered = false;
  let target = 0;
  function resetEntered() {
    entered = false;
    closeSlashMenu();
    closeSlashReply();
  }
  watch(text, resetEntered, { flush: 'sync' });
  watch([draft, currentCharacterId, currentSessionId, () => store.chatRevision], () => {
    target++;
    resetEntered();
  }, { flush: 'sync' });

  async function send(standalone?: string, quick = false): Promise<void> {
    if (blockDuringRestore()) return;
    const source = draft.value;
    const originalText = source.text;
    const raw = standalone ?? originalText.trim();
    const value = raw.startsWith('//') ? raw.slice(1) : raw;
    const files = standalone === undefined ? [...source.attachments] : [];
    const characterId = currentCharacterId.value;
    const sessionId = currentSessionId.value;
    const revision = store.chatRevision;
    if ((!value && !files.length) || generating.value || source.sending || !characterId) return;
    if (isCommand(raw)) {
      const imgCmd = parseImgSlashCommand(raw);
      if (!entered && !(quick && imgCmd)) return showCommandError('请在输入框手动输入或编辑命令。发送斜杠开头的正文请用 //。');
      if (files.length) return showCommandError('命令不能同时发送附件，请先移除附件或用 // 发送正文。');
      if (!sessionId) return showCommandError('请先新建或选择会话，再执行命令。');
      if (imgCmd && !imgCmd.prompt) return showCommandError('请在 /img 后输入画面描述。');
      const epoch = target;
      const current = () => epoch === target && !restoring.value && source === draft.value &&
        characterId === currentCharacterId.value && sessionId === currentSessionId.value && revision === store.chatRevision;
      const unchanged = () => standalone !== undefined || (source.text === originalText && !source.attachments.length);
      drafts.setSending(source, true);
      closeSlashMenu();
      closeSlashReply();
      let reply = '';
      try {
        if (imgCmd) {
          const images = useImageGenStore();
          if (!images.enabled) {
            showCommandError('请先在生图工作台开启并配置生图引擎。');
            store.openSettingsAt('imageGen');
            return;
          }
          const last = [...store.messages].reverse().find(m => m.role === 'assistant' && m.id > 0);
          const generated = await images.generateFromSlash({ sessionId, targetMessageId: last?.id, ...imgCmd });
          if (!generated) return;
        } else {
          if (!slashCommands.value.length) await loadSlashCommands();
          if (!current() || !unchanged() || generating.value) return;
          if (!slashCommands.value.length) return showCommandError('暂时无法获取命令列表，请稍后重试。');
          const name = raw.match(/^\/([\w-]+)(?=\s|\||$)/)?.[1]?.toLowerCase();
          if (!name || !slashCommands.value.some(item => item.name === name)) {
            return showCommandError('输入框不支持这条命令。输入 / 查看可用命令，输入 // 发送斜杠开头的正文。');
          }
          const apply = options.startSlash?.();
          if (name === 'event-emit' && !apply) return showCommandError('发送事件前请打开已授权的互动卡片。');
          const result = await api.executeSessionSlash(sessionId, raw);
          if (!current()) return;
          if (result?.ok !== true || typeof result.pipe !== 'string' ||
              !Array.isArray(result.outputs) || result.outputs.some(line => typeof line !== 'string') ||
              (result.events !== undefined && (!Array.isArray(result.events) ||
                result.events.some(event => !event || typeof event.name !== 'string' || !Array.isArray(event.args))))) {
            if (unchanged()) showCommandError('命令未完成，请检查命令和参数后重试。');
            return;
          }
          const delivered = apply?.(result);
          const lines = [...result.outputs];
          if (result.pipe && lines.at(-1) !== result.pipe) lines.push(result.pipe);
          if (result.events?.length && !delivered) lines.push('当前没有可用的互动卡片，事件未送达。');
          reply = lines.join('\n').trim() || '命令已执行。';
        }
        if (!current() || !unchanged()) return;
        if (standalone === undefined) drafts.acceptChatSend(source, originalText, []);
        if (reply) slashReply.value = { text: reply, error: false };
      } catch {
        if (current() && unchanged()) showCommandError('未收到命令的有效回执，草稿已保留。请先核对执行结果。');
      } finally {
        drafts.setSending(source, false);
      }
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
      if (!content || restoring.value || revision !== store.chatRevision ||
          characterId !== currentCharacterId.value || sessionId !== currentSessionId.value) return;
      const outcome = await store.sendMessage(content, payload);
      if (!outcome.accepted) return;
      if (standalone !== undefined) {
        showToast('已单独发送快捷内容，原草稿和附件已保留', 'info');
        return;
      }
      drafts.acceptChatSend(source, originalText, sentFiles);
      releasePreviews(sentFiles);
    } catch (err) {
      showToast(`发送失败，草稿已保留：${err instanceof Error ? err.message : '读取附件或提交消息失败'}`, 'error');
    } finally {
      drafts.setSending(source, false);
    }
  }

  function onKeydown(e: KeyboardEvent): void {
    if (e.isComposing || composing.value || e.keyCode === 229 || e.shiftKey) return;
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
        e.preventDefault();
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
    if (e.key === 'Enter') {
      e.preventDefault();
      void send();
    }
  }

  // 快速回复与快捷栏共用发送前检查。
  const { quickAutoSend, syncQuickAutoSend, toggleQuickAutoSend } = useQuickReplyMode();
  const enabledQuickReplies = computed(() => quickReplies.value.filter((r) => r.enabled && r.content.trim()));

  function fillQuickReply(r: api.QuickReplyRecord): void {
    const content = r.content.trim();
    if (!content) return;
    onQuickBarPrompt(content, quickAutoSend.value);
  }

  function openQuickRepliesManager(): void {
    store.openSettingsAt('quickReplies');
  }

  // ===== slash 输入联想(阶段四 4c):/ 开头下拉补全命令 =====
  const slashCommands = ref<api.SlashCommandMeta[]>([]);
  const slashMenuOpen = ref(false);
  const slashFiltered = ref<api.SlashCommandMeta[]>([]);
  const slashIndex = ref(0);

  let fetching: Promise<void> | undefined;
  function loadSlashCommands() {
    if (fetching) return fetching;
    fetching = api.listSlashCommands().then(commands => {
      slashCommands.value = Array.isArray(commands) ? commands.filter(c => c && typeof c.name === 'string' &&
        typeof c.description === 'string' && typeof c.params === 'string') : [];
      if (entered && textareaRef.value === textareaRef.value?.ownerDocument.activeElement) refreshSlashMenu();
    }).catch(() => {}).finally(() => { fetching = undefined; });
    return fetching;
  }

  function updateSlashMenu(): void {
    entered = true;
    refreshSlashMenu();
  }

  function refreshSlashMenu(): void {
    const cursor = textareaRef.value?.selectionStart ?? text.value.length;
    const word = wordBeforeCursor(text.value, cursor);
    const head = text.value.slice(0, cursor - word.length).trim();
    if (word.startsWith('/') && (!head || (isCommand(head) && head.endsWith('|')))) {
      const filtered = word === '/' ? slashCommands.value : filterCommands(word.slice(1), slashCommands.value);
      if (filtered.length && !filtered.some(c => '/' + c.name === word && !c.params)) {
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
    if (!entered || !slashMenuOpen.value) return;
    const command = slashFiltered.value.find(option => option.name === name);
    if (!command) return;
    const cursor = textareaRef.value?.selectionStart ?? text.value.length;
    const prefix = text.value.slice(0, cursor).replace(/(\S+)$/, '');
    const tail = text.value.slice(cursor).replace(/^[\w-]*/, '');
    const insert = prefix + '/' + name + (command.params && !/^\s/.test(tail) ? ' ' : '');
    text.value = insert + tail;
    entered = true;
    slashMenuOpen.value = false;
    const epoch = target;
    void nextTick(() => {
      const el = textareaRef.value;
      if (el && epoch === target && text.value === insert + tail) {
        el.focus();
        el.setSelectionRange(insert.length, insert.length);
      }
    });
  }

  watch(slashIndex, async () => {
    await nextTick();
    textareaRef.value?.ownerDocument.querySelector('.slashList .selected')?.scrollIntoView?.({block: 'nearest'});
  });

  onMounted(() => {
    void nextTick(autoGrow);
    void loadSlashCommands();
    void store.loadQuickReplies().catch(() => {});
    syncQuickAutoSend();
    if (typeof window !== 'undefined' && typeof window.matchMedia === 'function') {
      narrowMq = window.matchMedia('(max-width: 767px)');
      syncNarrow();
      narrowMq.addEventListener('change', syncNarrow);
    }
    if (typeof window !== 'undefined') {
      window.addEventListener('kedai:pick-chat-attachment', onPickAttachmentEvent);
    }
  });

  onUnmounted(() => {
    target++;
    releasePreviews([...previewUrls.keys()]);
    narrowMq?.removeEventListener('change', syncNarrow);
    narrowMq = null;
    if (typeof window !== 'undefined') {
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
    restoring,
    store,
    generating,
    stopping,
    currentCharacterId,
    currentSessionId,
    agentMode,
    model,
    models,
    reasoningEffort,
    antiTruncHint,
    text,
    sending,
    textareaRef,
    narrowViewport,
    composerPlaceholder,
    quickBar,
    scriptShortcuts,
    onQuickBarPrompt,
    draftStorageFailed: computed(() => drafts.draftStorageFailed),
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
    slashReply,
    closeSlashReply,
    slashFiltered,
    slashIndex,
    updateSlashMenu,
    closeSlashMenu,
    applySlash,
    switchingModel,
    onModelSelect,
  };
}
