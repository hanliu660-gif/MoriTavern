import { requestTopDialogClose } from '../../composables/useDialogFocus';
import { ref, computed, onMounted, onBeforeUnmount, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useAppStore } from '../../store';
import { computeHitRate } from '../../contextStats';
import {
  containsFrontend, hasCardScript, hasRenderableScripts,
  shouldShowJsAuthHint,
  shouldShowRenderHint,
} from '../../renderHints';
import { askConfirm, askPrompt, showToast } from '../../composables/useFeedback';
import { useUserPersona } from '../../composables/useUserPersona';
import { useCharacterPresets } from '../../stores/characterPresets';
import { mergedRegexScripts } from '../../utils/regexMerge';

export function formatSessionUpdatedAt(raw: string): string {
  const d = new Date(raw);
  if (Number.isNaN(d.getTime())) return '';
  return d.toLocaleString('zh-CN', { month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', hour12: false });
}

export function useChatTopbarController() {
  const store = useAppStore();
  const userPersona = useUserPersona();
  const {
    currentSessionId,
    currentCharacterId,
    sessions,
    currentCharacter,
    currentCharacterName,
    currentGreetings,
    renderHtml,
    currentScriptAuthorized,
    regexScripts,
    presetRegexScripts,
  } = storeToRefs(store);

  const currentMaskList = computed(() =>
    userPersona.config.value.enabled ? userPersona.personas.value : [],
  );
  const activeCharMaskId = computed(() => {
    const cid = currentCharacterId.value;
    if (!cid) return '';
    return userPersona.config.value.character_bindings?.[cid] ?? '';
  });
  const activeMaskBadge = computed(() => {
    if (!userPersona.config.value.enabled || currentMaskList.value.length === 0) return '';
    const bound = activeCharMaskId.value
      ? currentMaskList.value.find((m) => m.id === activeCharMaskId.value)
      : currentMaskList.value.find((m) => m.id === userPersona.config.value.default_persona_id);
    return bound?.name?.trim() ?? '';
  });

  // 单卡专属预设绑定（切卡自动生效，不污染全局激活预设）
  const characterPresets = useCharacterPresets();
  const { presetList, presetBindings } = storeToRefs(characterPresets);
  const activeCharPresetId = computed(() => {
    const cid = currentCharacterId.value;
    return cid ? presetBindings.value[cid] ?? '' : '';
  });
  const activePresetBadge = computed(() => {
    const pid = activeCharPresetId.value;
    if (!pid) return '';
    return presetList.value.find((p) => p.id === pid)?.name?.trim() ?? '';
  });

  async function loadPresetBindings(): Promise<void> {
    try {
      await characterPresets.refresh();
    } catch {
      // 忽略后端暂不可达
    }
  }

  watch(() => store.settingsOpen, open => {
    if (!open) void loadPresetBindings();
  });

  async function onPickCharacterPreset(presetId: string | null): Promise<void> {
    const cid = currentCharacterId.value;
    if (!cid) return;
    try {
      await characterPresets.bind(cid, presetId);
      if (store.currentCharacterId !== cid) return;
      void store.loadPresetRegexScripts(cid);
      moreOpen.value = false;
      const label = presetId
        ? (presetList.value.find((p) => p.id === presetId)?.name || '专属预设')
        : '跟随全局预设';
      showToast(`当前角色已绑定「${label}」（不改全局预设）`, 'success');
    } catch (e: unknown) {
      showToast(`绑定预设失败：${e instanceof Error ? e.message : String(e)}`, 'error');
    }
  }

  async function onPickCharacterMask(personaId: string | null): Promise<void> {
    const cid = currentCharacterId.value;
    if (!cid) return;
    const revision = store.chatRevision;
    const ok = await userPersona.bindCharacter(cid, personaId);
    if (ok && currentCharacterId.value === cid && revision === store.chatRevision) {
      moreOpen.value = false;
      if (currentSessionId.value && !store.chatUnavailable && !store.generating) void store.loadHistory(currentSessionId.value);
      const label = personaId
        ? (currentMaskList.value.find((m) => m.id === personaId)?.name || '已切换面具')
        : '全局默认面具';
      showToast(`当前角色已切换为「${label}」`, 'success');
    }
  }

  /** 当前角色正则脚本 + 生效 ST 预设正则 + 全局正则库(渲染引导条的可渲染判定) */
  const currentScripts = computed(() =>
    mergedRegexScripts(
      regexScripts.value,
      currentCharacter.value?.regex_scripts ?? [],
      presetRegexScripts.value,
    ),
  );

  const frontend = computed(() => containsFrontend(store.messages) || hasRenderableScripts(currentScripts.value));
  const scripted = computed(() => frontend.value && (
    containsFrontend(store.messages, hasCardScript) || hasRenderableScripts(currentScripts.value, hasCardScript)
  ));
  const renderHintDismissed = ref<Set<string>>(new Set());
  const jsHintDismissed = ref<Set<string>>(new Set());
  const authorNoteOpen = ref(false);
  const promptInspectorOpen = ref(false);
  const sessionSheetOpen = ref(false);

  /** 窄屏「⋯」菜单:HTML/JS 开关与 token 矩阵的收容处;点击外部/Esc 关闭。 */
  const moreOpen = ref(false);
  const topbarEl = ref<HTMLElement | null>(null);

  function dispatchNav(eventName: 'kedai:nav-sidebar' | 'kedai:nav-toolbox' | 'kedai:nav-settings'): void {
    moreOpen.value = false;
    sessionSheetOpen.value = false;
    window.dispatchEvent(new Event(eventName));
  }

  function openSessionSheet(): void {
    if (!currentCharacterId.value) return;
    moreOpen.value = false;
    store.openCharacterHub(currentCharacterId.value, 'stats');
  }

  /** 两条提示共用的判定输入(真值表见 renderHints.ts 与其测试) */
  const hintState = computed(() => {
    const id = currentCharacterId.value;
    return {
      characterId: id,
      renderHtml: renderHtml.value,
      scriptAuthorized: currentScriptAuthorized.value,
      hasRenderable: renderHtml.value ? scripted.value : frontend.value,
      renderHintDismissed: !!id && renderHintDismissed.value.has(id),
      jsHintDismissed: !!id && jsHintDismissed.value.has(id),
    };
  });
  const renderHintVisible = computed(() => shouldShowRenderHint(hintState.value));
  function dismissRenderHint(): void {
    const id = currentCharacterId.value;
    if (!id) return;
    const next = new Set(renderHintDismissed.value);
    next.add(id);
    renderHintDismissed.value = next;
  }
  /** 一键开启 HTML 渲染;JS 授权由引导条上的独立按钮触发(高危操作不合并进一次点击) */
  function enableRenderFromHint(): void {
    store.setRenderHtml(true);
    dismissRenderHint();
  }

  const jsAuthHintVisible = computed(() => shouldShowJsAuthHint(hintState.value));
  function dismissJsAuthHint(): void {
    const id = currentCharacterId.value;
    if (!id) return;
    const next = new Set(jsHintDismissed.value);
    next.add(id);
    jsHintDismissed.value = next;
  }

  // 会话切换
  async function onSessionChange(e: Event): Promise<void> {
    const id = (e.target as HTMLSelectElement).value;
    if (id) await store.switchSession(id);
  }

  /** 重命名当前会话(Phase 3) */
  async function onRenameCurrentSession(): Promise<void> {
    const sid = currentSessionId.value;
    if (!sid || store.chatUnavailable) return;
    const revision = store.chatRevision;
    const cur = sessions.value.find((s) => s.id === sid);
    const next = await askPrompt({
      title: '重命名会话',
      defaultValue: cur?.title ?? '',
      placeholder: '输入新的会话标题',
      confirmText: '保存',
    });
    if (next === null || revision !== store.chatRevision || sid !== currentSessionId.value || store.chatUnavailable) return;
    const trimmed = next.trim();
    if (!trimmed) {
      showToast('会话标题不能为空', 'error');
      return;
    }
    try {
      if (!await store.renameSession(sid, trimmed) || revision !== store.chatRevision) return;
      showToast('会话已重命名', 'success');
    } catch (e) {
      showToast(`重命名失败：${(e as Error).message}`, 'error');
    }
  }

  async function confirmScriptAuthorization(): Promise<void> {
    const id = currentCharacterId.value;
    if (!id) return;
    const revision = store.chatRevision;
    const hash = store.currentScriptHash;
    const stillCurrent = () => id === currentCharacterId.value && revision === store.chatRevision &&
      hash === store.currentScriptHash;
    if (currentScriptAuthorized.value) {
      const ok = await askConfirm({
        title: '撤销脚本授权',
        message: `撤销“${currentCharacterName.value}”当前脚本版本的执行授权？\n\n安全 HTML 仍可显示，但角色卡 JavaScript 将停止执行。`,
        confirmText: '撤销授权',
        danger: true,
      });
      if (ok && stillCurrent()) store.revokeCharacterScripts(id);
      return;
    }
    const accepted = await askConfirm({
      title: '授权角色卡脚本',
      message:
        `允许“${currentCharacterName.value}”执行角色卡 JavaScript？\n\n` +
        '脚本可能修改消息卡片并读取当前会话变量。MoriTavern 会隔离宿主 window/document，并遮蔽网络、存储与 API token，' +
        '但兼容执行器不是浏览器级安全沙箱。仅在信任角色卡来源时开启。\n\n' +
        '授权仅适用于此角色与当前脚本内容；脚本变化后会自动失效。',
      confirmText: '允许执行',
    });
    if (accepted && stillCurrent()) await store.authorizeCurrentCharacterScripts();
  }

  /** 当前请求的 prompt 缓存命中率:命中率计算抽到 contextStats.ts(computeHitRate,与优化面板共用) */
  const hitRate = computed<number | null>(() => computeHitRate(store.lastUsage));

  const budgetLimit = computed(() => store.sessionTokenBudget ?? 0);
  const budgetUsed = computed(() => store.lastUsage?.total_tokens ?? 0);
  const budgetOver = computed(() => budgetLimit.value > 0 && budgetUsed.value >= budgetLimit.value);

  /**
   * 顶栏技术矩阵(UIQ-4):CTX / 本轮 / 命中 / 预算。
   * 宽屏显示为 1×4 发丝格;<1280px 收进「⋯」菜单,避免把会话/模型挤出顶栏。
   */
  const topbarStats = computed(() => {
    const items: Array<{ key: string; label: string; value: string; over: boolean; tone?: 'good' | 'low' | 'muted' }> = [
      { key: 'ctx', label: 'CTX', value: store.contextTokens.toLocaleString(), over: false },
      { key: 'turn', label: '本轮', value: (store.lastUsage?.total_tokens ?? 0).toLocaleString(), over: false },
    ];
    if (hitRate.value !== null) {
      const tone = hitRate.value >= 70 ? 'good' : hitRate.value < 40 ? 'low' : undefined;
      items.push({ key: 'hit', label: '命中', value: `${hitRate.value}%`, over: false, tone });
    } else {
      items.push({ key: 'hit', label: '命中', value: '—', over: false, tone: 'muted' });
    }
    if (budgetLimit.value > 0) {
      items.push({
        key: 'budget',
        label: '预算',
        value: `${budgetUsed.value.toLocaleString()}/${budgetLimit.value.toLocaleString()}`,
        over: budgetOver.value,
      });
    }
    return items;
  });

  const statsTitle = computed(() =>
    hitRate.value !== null
      ? `当前缓存命中 ${hitRate.value}%，点击查看缓存健康与上下文水位`
      : '当前通道未上报缓存字段，点击查看缓存健康与上下文水位',
  );

  function openCacheHealth(): void {
    moreOpen.value = false;
    store.openOptimize();
  }

  async function onClearCurrentSession(): Promise<void> {
    moreOpen.value = false;
    const id = currentSessionId.value;
    const count = store.messages.length;
    if (!id || !count || store.generating || store.chatUnavailable) return;
    const revision = store.chatRevision;
    const name = sessions.value.find(s => s.id === id)?.title || '当前会话';
    const ok = await askConfirm({
      title: '清空当前会话',
      message: `将删除「${name}」的全部 ${count} 条消息。保留会话、角色卡和其他会话。此操作无法撤销。`,
      confirmText: '清空',
      danger: true,
    });
    if (!ok) return;
    if (revision !== store.chatRevision || id !== currentSessionId.value || count !== store.messages.length || store.generating || store.chatUnavailable) {
      showToast('会话已变化，请重新确认。', 'error');
      return;
    }
    try {
      await store.clearCurrentChat();
    } catch (err) {
      showToast(`清空失败：${(err as Error).message}`, 'error');
    }
  }

  function openAuthorNoteFromMenu(): void {
    moreOpen.value = false;
    authorNoteOpen.value = true;
  }

  function openBranchTreeFromMenu(): void {
    moreOpen.value = false;
    store.openBranchTree();
  }

  async function exportCleanFromMenu(format: 'md' | 'html'): Promise<void> {
    moreOpen.value = false;
    const sid = currentSessionId.value;
    if (!sid || store.chatUnavailable) return;
    const revision = store.chatRevision;
    try {
      const [
        { fetchCleanChatExport },
        { sanitizeExportFileName, saveHtmlFile, saveMarkdownFile },
        { reportExportSuccess },
      ] = await Promise.all([
        import('../../api/phase3'),
        import('../../exportFile'),
        import('../../composables/useExportFeedback'),
      ]);
      if (revision !== store.chatRevision || store.chatUnavailable) return;
      const text = await fetchCleanChatExport(sid, format);
      const cur = sessions.value.find((s) => s.id === sid);
      const fileName = `${sanitizeExportFileName(cur?.title || 'story', 'story')}-干净阅读版.${format}`;
      const res = format === 'html' ? await saveHtmlFile(fileName, text) : await saveMarkdownFile(fileName, text);
      if (!res.saved) return;
      reportExportSuccess(res, `已导出干净阅读版（.${format}）`);
    } catch (e: unknown) {
      showToast(`导出失败：${e instanceof Error ? e.message : String(e)}`, 'error');
    }
  }

  async function exportJsonlFromMenu(): Promise<void> {
    moreOpen.value = false;
    const sid = currentSessionId.value;
    if (!sid || store.chatUnavailable) return;
    const revision = store.chatRevision;
    try {
      const [
        { exportChatJsonl },
        { sanitizeExportFileName, saveJsonlFile },
        { reportExportSuccess },
      ] = await Promise.all([
        import('../../api/sessions'),
        import('../../exportFile'),
        import('../../composables/useExportFeedback'),
      ]);
      if (revision !== store.chatRevision || store.chatUnavailable) return;
      const text = await exportChatJsonl(sid);
      const cur = sessions.value.find((s) => s.id === sid);
      const fileName = `${sanitizeExportFileName(cur?.title || 'chat', 'chat')}.jsonl`;
      const res = await saveJsonlFile(fileName, text);
      if (!res.saved) return;
      reportExportSuccess(res, '已导出 SillyTavern .jsonl 记录');
    } catch (e: unknown) {
      showToast(`导出失败：${e instanceof Error ? e.message : String(e)}`, 'error');
    }
  }

  function openAudioPlayerFromMenu(): void {
    moreOpen.value = false;
    window.dispatchEvent(new Event('kedai:toggle-audio'));
  }

  function onAndroidBack(e: Event): void {
    if (e.defaultPrevented) return;
    // 作者注和请求预览有自己的焦点与关闭逻辑，确认框打开时也只让最上层处理。
    if ((authorNoteOpen.value || promptInspectorOpen.value) && requestTopDialogClose()) {
      e.preventDefault();
      return;
    }
    if (sessionSheetOpen.value) {
      e.preventDefault();
      sessionSheetOpen.value = false;
      return;
    }
    if (promptInspectorOpen.value) {
      e.preventDefault();
      promptInspectorOpen.value = false;
      return;
    }
    if (authorNoteOpen.value) {
      e.preventDefault();
      authorNoteOpen.value = false;
      return;
    }
    if (!moreOpen.value) return;
    e.preventDefault();
    moreOpen.value = false;
  }

  function onCloseLocalModals(e: Event): void {
    let closed = false;
    if (sessionSheetOpen.value) {
      sessionSheetOpen.value = false;
      closed = true;
    }
    if (promptInspectorOpen.value) {
      promptInspectorOpen.value = false;
      closed = true;
    }
    if (authorNoteOpen.value) {
      authorNoteOpen.value = false;
      closed = true;
    }
    if (moreOpen.value) {
      moreOpen.value = false;
      closed = true;
    }
    if (closed) e.preventDefault();
  }

  function onDocumentPointerDown(event: PointerEvent): void {
    if (!moreOpen.value) return;
    const target = event.target as Node | null;
    if (target && !topbarEl.value?.contains(target)) moreOpen.value = false;
  }

  function onDocumentKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') moreOpen.value = false;
  }

  function onExternalAuthorNote(): void {
    if (currentSessionId.value) authorNoteOpen.value = true;
  }
  function onExternalPromptInspector(): void {
    if (currentSessionId.value) promptInspectorOpen.value = true;
  }

  onMounted(() => {
    document.addEventListener('pointerdown', onDocumentPointerDown);
    document.addEventListener('keydown', onDocumentKeydown);
    window.addEventListener('kedai:open-author-note', onExternalAuthorNote);
    window.addEventListener('kedai:open-prompt-inspector', onExternalPromptInspector);
    window.addEventListener('kedai:back', onAndroidBack);
    window.addEventListener('kedai:close-local-modals', onCloseLocalModals);
    void loadPresetBindings();
  });
  onBeforeUnmount(() => {
    document.removeEventListener('pointerdown', onDocumentPointerDown);
    document.removeEventListener('keydown', onDocumentKeydown);
    window.removeEventListener('kedai:open-author-note', onExternalAuthorNote);
    window.removeEventListener('kedai:open-prompt-inspector', onExternalPromptInspector);
    window.removeEventListener('kedai:back', onAndroidBack);
    window.removeEventListener('kedai:close-local-modals', onCloseLocalModals);
  });

  return {
    store,
    currentMaskList,
    activeCharMaskId,
    activeMaskBadge,
    presetList,
    activeCharPresetId,
    activePresetBadge,
    onPickCharacterPreset,
    onPickCharacterMask,
    currentSessionId,
    currentCharacterId,
    sessions,
    currentCharacterName,
    currentGreetings,
    renderHtml,
    currentScriptAuthorized,
    authorNoteOpen,
    promptInspectorOpen,
    sessionSheetOpen,
    dispatchNav,
    openSessionSheet,
    currentScripts,
    frontend,
    renderHintVisible,
    dismissRenderHint,
    enableRenderFromHint,
    jsAuthHintVisible,
    jsHintDismissed: computed(() => hintState.value.jsHintDismissed),
    dismissJsAuthHint,
    onSessionChange,
    onRenameCurrentSession,
    confirmScriptAuthorization,
    topbarStats,
    statsTitle,
    openCacheHealth,
    moreOpen,
    topbarEl,
    onClearCurrentSession,
    openAuthorNoteFromMenu,
    openBranchTreeFromMenu,
    exportCleanFromMenu,
    exportJsonlFromMenu,
    openAudioPlayerFromMenu,
  };
}
