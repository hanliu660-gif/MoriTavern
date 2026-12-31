// 界面偏好 store:各弹窗/面板开关、启动动画、安全 HTML 渲染开关(按角色卡记忆 + 全局默认)。
// 从 store.ts 按领域拆分。跨 store 依赖(M5 断环后)均为叶子模块:
//   - currentCharacterId 读回调桥(storeBridge.ts,owner 为 character store);
//   - 保存全局 render_html 走回调桥(storeBridge.ts,由 genSettings 注册队列保存);
//   - 反向注册两个 sink(renderHtml 默认值通知 / task 用的界面偏好能力)。
// 本 store 不顶层 import 任何其他 store,成为依赖图的汇点。
import { defineStore } from 'pinia';
import { computed, ref, watch } from 'vue';
import { LocalRenderHtmlPreferenceStore } from '../renderHtmlPreference';
import type { SettingsNavRequest, SettingsSectionKey, TutorialPanelKey } from '../onboarding';
import {
  currentCharacterIdValue,
  queueSettingsSave,
  registerRenderHtmlDefaultSink,
} from './storeBridge';

/**
 * 双库分叉提示里的单条「另一套库」(DB-7)。
 *
 * 结构上与 `api/diagnostics.ts` 的 `SplitDataDir` 同形,但**刻意各自声明**:
 * 展示层(components, L3)只依赖 store(L2)手里的视图模型,不反向依赖 api 层的
 * 线格式类型;将来端点形状演进时,适配只发生在 `setSplitDataDirs` 这一处。
 */
/** 前端 HTML / iframe 渲染深度（0 = 全部楼层；3/5/10 = 仅最近 N 楼渲染重界面，旧楼可单楼展开） */
export type HtmlRenderDepth = 0 | 3 | 5 | 10;
/** 对话阅读排版：theater = 剧场书卷（AI 去气泡通栏阅读），bubble = 经典气泡 */
export type ChatLayoutStyle = 'theater' | 'bubble';
/** 聊天正文文字大小范围（单位 px，以 rem 写入 --chat-font-size 兼顾系统字号缩放） */
export const CHAT_FONT_SIZE_MIN = 12;
export const CHAT_FONT_SIZE_MAX = 24;
export const CHAT_FONT_SIZE_DEFAULT = 16;
export const CHAT_FONT_SIZE_KEY = 'kedai.chat-font-size.v1';

export function normalizeChatFontSize(raw: unknown): number | null {
  if (raw === null || raw === undefined || raw === '') return null;
  const n = typeof raw === 'number' ? raw : Number(raw);
  if (!Number.isFinite(n)) return null;
  return Math.min(CHAT_FONT_SIZE_MAX, Math.max(CHAT_FONT_SIZE_MIN, Math.round(n)));
}

export function chatFontSizeToRem(px: number): string {
  return `${Number((px / 16).toFixed(4))}rem`;
}

export interface SplitDataDirItem {
  /** 另一套库的绝对路径(给用户定位用) */
  path: string;
  /** 判定依据的中文说明,如「settings.json + 数据库」 */
  evidence: string;
}

/** store 内的分叉提示载荷:当前目录 + 其它库(字段名用 camelCase 与前端惯例一致) */
export interface SplitDataDirsNotice {
  dataDir: string;
  others: SplitDataDirItem[];
}

export const useUiPrefsStore = defineStore('app.uiPrefs', () => {  // ===== 弹窗/面板开关 =====
  // 阅读器内的设置由 Volume 挂载。独立弹窗与 modals.ts 保持一一对应。
  const settingsOpen = ref(false);
  /** 提示词顺序管理面板开关 */
  /** 右侧 Agent 面板开关(默认收起;唯一可见性来源,不再由生成状态强行覆盖) */
  const agentPanelOpen = ref(false);
  /**
   * Agent 面板「本会话内不再自动展开」抑制标记(仅内存态,不持久化)。
   * 用户主动收起后置位:本轮会话内生成不再自动弹出面板,尊重用户选择;
   * 新建/切换会话时复位,恢复「生成开始时自动展开一次」的便利。
   */
  const agentPanelAutoSuppressed = ref(false);
  function openImageGallery(): void {
    imageGalleryOpen.value = true;
  }
  function closeImageGallery(): void {
    imageGalleryOpen.value = false;
  }
  function openBranchTree(): void {
    branchTreeOpen.value = true;
  }
  function closeBranchTree(): void {
    branchTreeOpen.value = false;
  }
  function openBookshelf(): void {
    bookshelfOpen.value = true;
  }
  function closeBookshelf(): void {
    bookshelfOpen.value = false;
  }
  function openCharacterHub(
    characterId?: string | null,
    tab: 'stats' | 'worldbook' | 'persona' | 'overview' = 'stats',
  ): void {
    characterHubTargetId.value = characterId ?? null;
    characterHubTab.value = tab;
    characterHubOpen.value = true;
  }
  function closeCharacterHub(): void {
    characterHubOpen.value = false;
  }
  function openGroupChat(): void {
    groupChatOpen.value = true;
  }
  function closeGroupChat(): void {
    groupChatOpen.value = false;
  }
  function openPhoneSim(): void {
    phoneSimOpen.value = true;
  }
  function closePhoneSim(): void {
    phoneSimOpen.value = false;
  }
  function openMemory(): void {
    memoryOpen.value = true;
  }
  function openOptimize(): void {
    optimizeOpen.value = true;
  }
  const worldBooksOpen = ref(false);
  const quickRepliesOpen = ref(false);
  /** 全会话艺术画廊弹窗开关 */
  const imageGalleryOpen = ref(false);
  /** 剧情分支树弹窗开关（Phase 3.3） */
  const branchTreeOpen = ref(false);
  /** 宽屏角色书架展厅弹窗开关（Phase 3.3） */
  const bookshelfOpen = ref(false);
  /** 角色档案与存档统计中心弹窗开关（Character Hub） */
  const characterHubOpen = ref(false);
  /** 角色档案中心目标角色 ID（null = 跟随当前选中角色） */
  const characterHubTargetId = ref<string | null>(null);
  /** 角色档案中心初始页签 */
  const characterHubTab = ref<'stats' | 'worldbook' | 'persona' | 'overview'>('stats');
  /** 多角色群聊创建与管理弹窗开关（Phase 4.1） */
  const groupChatOpen = ref(false);
  /** 剧情联动小手机弹窗开关（Phase 4.2） */
  const phoneSimOpen = ref(false);
  const audioOpen = ref(false);
  /** 附件管理弹窗开关(IMPHUB 步骤 D) */
  /** 综合导入 / 导出弹窗开关(IMPHUB 步骤 C) */
  const importBundleOpen = ref(false);
  const scriptsOpen = ref(false);
  const macrosOpen = ref(false);
  const eventsOpen = ref(false);
  const optimizeOpen = ref(false);
  /** 记忆库弹窗开关(跨会话记忆检索/置顶/清理;侧边栏一级入口) */
  const memoryOpen = ref(false);
  /**
   * 新手教程弹窗开关(首启引导;启动后由 App.vue 判定是否打开,关于页可重开)。
   * 教程关闭即写「已完成」标记(见 onboarding.ts),故本开关不需要持久化。
   */
  const onboardingOpen = ref(false);
  /**
   * 退出确认弹窗开关。打开时机:桌面壳下发 kedai://close-requested(用户点了窗口关闭),
   * 或 Android 返回键已无弹窗/抽屉可退。确认后发 kedai://exit-app 退出,
   * 取消则发 kedai://close-cancelled 让壳复位二次关闭兜底标记。
   */
  const exitConfirmOpen = ref(false);
  function cancelExit(): void { exitConfirmOpen.value = false; }

  /**
   * 全部模态开关的汇总(不含悬浮音频面板——它不覆盖阅读区)。
   * App 级环境层据此暂停:模态/抽屉打开后背景冻结,避免 30fps 动画画布
   * 在遮罩下继续逐帧绘制与合成。
   */
  const modalFlagMap = {
    worldBooksOpen,
    quickRepliesOpen,
    imageGalleryOpen,
    branchTreeOpen,
    bookshelfOpen,
    characterHubOpen,
    groupChatOpen,
    phoneSimOpen,
    importBundleOpen,
    scriptsOpen,
    macrosOpen,
    eventsOpen,
    optimizeOpen,
    memoryOpen,
    onboardingOpen,
    exitConfirmOpen,
  } as const;
  type UiModalFlag = keyof typeof modalFlagMap;
  /** 可由综合设置打开并在关闭后自动回到综合设置的独立子面板(不含设置自身/新手教程/退出确认) */
  const SUB_PANEL_FLAGS: readonly UiModalFlag[] = [
    'worldBooksOpen',
    'quickRepliesOpen',
    'imageGalleryOpen',
    'branchTreeOpen',
    'bookshelfOpen',
    'characterHubOpen',
    'groupChatOpen',
    'phoneSimOpen',
    'importBundleOpen',
    'scriptsOpen',
    'macrosOpen',
    'eventsOpen',
    'optimizeOpen',
    'memoryOpen',
  ];
  const subPanelFlagSet: ReadonlySet<UiModalFlag> = new Set(SUB_PANEL_FLAGS);
  const modalFlags = Object.values(modalFlagMap);
  const overlayOpen = computed(
    () => settingsOpen.value || modalFlags.some((flag) => flag.value) || agentPanelOpen.value,
  );

  // ===== 综合设置 → 子面板 → 关闭后回到综合设置原位置 =====
  /** 当前等待返回综合设置的子面板与来源位置(仅内存态;从综合设置手动点开子面板时写入) */
  const settingsReturnTarget = ref<{
    readonly flag: UiModalFlag;
    readonly domain: string;
    readonly section: SettingsSectionKey;
  } | null>(null);
  /** 重开综合设置时待还原的功能域与分区(ReaderSection 挂载后立即消费清空) */
  const settingsRestore = ref<{
    readonly domain: string;
    readonly section: SettingsSectionKey;
  } | null>(null);

  /**
   * 从综合设置打开独立子面板:收起设置弹窗避免双层遮罩叠黑;
   * `returnOnClose = true` 时记住当前功能域与分区,子面板关闭后自动回到综合设置原位置。
   * 教程 `openSettingsPanel` 等外部直达入口传 `false`,保持关完直接回主界面的语义。
   */
  function openPanelFromSettings(
    flag: UiModalFlag,
    domain: string,
    section: SettingsSectionKey,
    returnOnClose = true,
  ): void {
    if (!subPanelFlagSet.has(flag)) return;
    settingsRestore.value = null;
    settingsReturnTarget.value =
      returnOnClose ? { flag, domain, section } : null;
    modalFlagMap[flag].value = true;
    settingsOpen.value = false;
  }

  /** 取消「关闭子面板后回到综合设置」(如角色档案切换/新建会话直接回到聊天区) */
  function cancelSettingsReturn(): void {
    settingsReturnTarget.value = null;
    settingsRestore.value = null;
  }

  /** 消费待还原的综合设置位置(ReaderSection 应用后调用,避免下次手动打开设置被旧位置劫持) */
  function consumeSettingsRestore(): { readonly domain: string; readonly section: SettingsSectionKey } | null {
    const target = settingsRestore.value;
    settingsRestore.value = null;
    return target;
  }

  watch(
    () => {
      const target = settingsReturnTarget.value;
      return target ? modalFlagMap[target.flag].value : null;
    },
    (isOpen, wasOpen) => {
      if (wasOpen !== true || isOpen !== false) return;
      const target = settingsReturnTarget.value;
      if (!target) return;
      // 子面板内部跳往另一个子面板(如提示词管理 → 去创建世界书):把返回锚点顺延给新面板
      const handoff = SUB_PANEL_FLAGS.find((f) => f !== target.flag && modalFlagMap[f].value);
      if (handoff) {
        settingsReturnTarget.value = { ...target, flag: handoff };
        return;
      }
      settingsReturnTarget.value = null;
      if (exitConfirmOpen.value || settingsOpen.value) return;
      settingsRestore.value = { domain: target.domain, section: target.section };
      settingsOpen.value = true;
    },
  );

  /** 启动动画是否完成 */
  const splashDone = ref(false);
  /** 弹窗懒加载失败提示(defineAsyncComponent onError 写入;flag 为重试所需的面板开关键) */
  const modalLoadError = ref<{ name: string; flag: string } | null>(null);
  /** 启动/切换时的数据加载失败提示(角色/会话/历史加载 catch 写入;下次加载成功时清除) */
  const dataLoadError = ref<string | null>(null);
  /**
   * 全局未捕获异常提示(计划批次 5.1;写入方为 main.ts 注册的 globalErrorHandlers)。
   * 与 dataLoadError 分开的原因:后者的横幅挂着一个「重试 = 重载角色列表」按钮,
   * 而未捕获异常没有对应的重试动作——混用会让用户点到一个与错误无关的重试。
   * 仅内存态:下次异常覆盖、用户关闭即清除,不持久化。
   */
  const globalError = ref<string | null>(null);
  /**
   * 双库分叉提示(DB-7):启动期检测到「另一套数据目录也有用户数据」时的横幅内容
   * (`null` = 无提示)。
   *
   * 与上面两个错误条分开的理由是**语义不同**:dataLoadError/globalError 是故障,
   * 分叉不是——当前这套库是好的,只是另外还有一套也在被用,用户可能在那边写过东西。
   * 故它可关闭且不重试(没有「重试」可言,只能由用户决定用哪一套),关掉即置 null。
   * 仅内存态:下次启动重新检测,不持久化(持久化会让用户永远看不到第二次提示,
   * 而分叉状态可能变化)。
   */
  const splitDataDirs = ref<SplitDataDirsNotice | null>(null);
  /** 记录双库分叉检测结果(接收方 App.vue 启动时写入;`others` 为空时不设置) */
  function setSplitDataDirs(report: { data_dir: string; others: SplitDataDirItem[] } | null): void {
    splitDataDirs.value =
      report && report.others.length > 0
        ? { dataDir: report.data_dir, others: report.others }
        : null;
  }
  /** 关闭双库分叉提示(用户已确认;本会话不再显示,下次启动重新检测) */
  function dismissSplitDataDirs(): void {
    splitDataDirs.value = null;
  }

  // ===== 设置分区定位请求(新手教程「带我去设置」) =====
  /**
   * 「打开综合设置并落到某个二级项」的请求(`null` = 无请求)。
   *
   * ReaderSection 消费请求，加载内容分区或转入独立弹窗。
   * `nonce` 递增:连续两次请求同一目标也要各触发一次(值相同不会让 watch 跳过)。
   */
  const settingsNav = ref<{ request: SettingsNavRequest; nonce: number } | null>(null);
  let settingsNavNonce = 0;
  const syncLanding = ref<'lan' | null>(null);

  function openSettingsIndex(): void {
    cancelSettingsReturn();
    settingsNav.value = null;
    syncLanding.value = null;
    settingsOpen.value = true;
  }

  // 退出保护会同步恢复开关，调用方须检查返回值再决定是否返回上一分区。
  function requestSettingsClose(): boolean {
    settingsOpen.value = false;
    return !settingsOpen.value;
  }

  /** 打开综合设置并定位到指定分区(教程/引导用;目标分区不存在时接收方保持原分区) */
  function openSettingsAt(section: SettingsSectionKey, syncTarget?: 'lan'): void {
    syncLanding.value = section === 'sync' ? (syncTarget ?? null) : null;
    cancelSettingsReturn();
    settingsNavNonce += 1;
    settingsNav.value = { request: { kind: 'section', section }, nonce: settingsNavNonce };
    settingsOpen.value = true;
  }

  /**
   * 打开综合设置并执行某个 action 型二级项(教程用)。
   * 接收方找不到同名 action 时**什么都不做、不报错**——指路失败不该把设置弹窗弄成异常态。
   */
  function openSettingsPanel(panel: TutorialPanelKey): void {
    cancelSettingsReturn();
    settingsNavNonce += 1;
    settingsNav.value = { request: { kind: 'panel', panel }, nonce: settingsNavNonce };
    settingsOpen.value = true;
  }

  /**
   * 消费掉定位请求(接收方 ReaderSection 应用后调用)。
   *
   * 必须消费而不是留着:设置弹窗是 v-if + 懒加载,首次「带我去设置」时**请求先于挂载**,
   * 接收方靠挂载时的 immediate 认领才定位得到;若不清空,用户日后手动打开综合设置会被
   * 上一次的请求带着跳分区。
   */
  function clearSettingsNav(): void {
    settingsNav.value = null;
  }

  // ===== 合并面板内部分区记忆(原为批次 3 L3 独立「调用情况」面板开关;面板合并后改作 tab 记忆) =====
  // localStorage 键保持不变(kedai.call-trace-open.v1),旧偏好平滑迁移:
  // 之前开着调用面板的用户,升级后打开合并面板落在「调用情况」tab。
  const CALL_TRACE_KEY = 'kedai.call-trace-open.v1';
  /** Agent 合并面板内部分区:true = 打开面板时落在「调用情况」tab;false = 「Agent 状态」tab */
  const callTraceOpen = ref<boolean>(readStoredCallTrace());
  function readStoredCallTrace(): boolean {
    try {
      return localStorage.getItem(CALL_TRACE_KEY) === '1';
    } catch {
      return false;
    }
  }
  watch(callTraceOpen, (v) => {
    try {
      localStorage.setItem(CALL_TRACE_KEY, v ? '1' : '0');
    } catch {
      /* 忽略 */
    }
  });

  // ===== 安全 HTML 渲染开关 =====
  /**
   * 消息 HTML 渲染开关(只控制安全 HTML,与 JavaScript 授权独立)。
   * 按角色卡记忆:每张卡在 localStorage 记录各自的开关,无记忆时回退全局默认
   * (settings.json 的 render_html)。当前 ref 恒为「当前角色卡的生效值」。
   */
  const renderHtml = ref(false);
  /** 全局默认 HTML 渲染开关(设置面板;无角色卡记忆时生效) */
  const defaultRenderHtml = ref(false);
  /** 每张角色卡的 HTML 渲染开关记忆(characterId -> boolean) */
  const renderHtmlPreferenceStore = new LocalRenderHtmlPreferenceStore(localStorage);
  const renderHtmlOverrides = ref<Record<string, boolean>>(renderHtmlPreferenceStore.read());

  /**
   * 按当前角色卡同步 HTML 渲染开关生效值:有角色卡记忆用记忆,否则用全局默认。
   * 程序性赋值走 restoring 闩锁,不触发持久化写入(避免为默认值凭空生成记忆)。
   */
  function syncRenderHtmlToCurrent(): void {
    const cid = currentCharacterIdValue();
    const v = cid && cid in renderHtmlOverrides.value
      ? renderHtmlOverrides.value[cid]
      : defaultRenderHtml.value;
    if (renderHtml.value === v) return;
    restoringRenderHtml = true;
    renderHtml.value = v;
  }

  /**
   * 程序性设置 HTML 渲染开关(引导条一键开启 / 顶栏与设置面板切换共用)。
   * 与 syncRenderHtmlToCurrent 的区别:后者是「按当前角色卡回读持久化值」,
   * 本函数是「用户显式改值」——赋值后由下方 watch 节流持久化(有卡写卡记忆,
   * 无卡写全局默认)。统一入口避免组件直接赋值绕过持久化闩锁与失败回滚。
   */
  function setRenderHtml(v: boolean): void {
    renderHtml.value = v;
  }

  /** 切换 HTML 渲染开关(等价于 setRenderHtml(!renderHtml)) */
  function toggleRenderHtml(): void {
    renderHtml.value = !renderHtml.value;
  }

  /** 删除角色卡时清理其 HTML 渲染开关记忆(随卡删除,不留孤儿数据) */
  function removeRenderHtmlOverride(characterId: string): void {
    if (!(characterId in renderHtmlOverrides.value)) return;
    const next = { ...renderHtmlOverrides.value };
    delete next[characterId];
    renderHtmlOverrides.value = next;
    renderHtmlPreferenceStore.write(next);
  }

  // 角色偏好在用户操作时同步落地，不能在定时器里重新取当前角色。
  let renderHtmlSaveTimer: ReturnType<typeof setTimeout> | undefined;
  let confirmedRenderHtml = defaultRenderHtml.value;
  let restoringRenderHtml = false;
  let globalRevision = 0;
  let savingRevision = 0;
  watch(renderHtml, (v) => {
    if (restoringRenderHtml) {
      restoringRenderHtml = false;
      return;
    }
    const cid = currentCharacterIdValue();
    if (cid) {
      const next = { ...renderHtmlOverrides.value, [cid]: v };
      renderHtmlOverrides.value = next;
      renderHtmlPreferenceStore.write(next);
      return;
    }
    const revision = ++globalRevision;
    savingRevision = revision;
    defaultRenderHtml.value = v;
    clearTimeout(renderHtmlSaveTimer);
    renderHtmlSaveTimer = setTimeout(() => {
      void queueSettingsSave({ render_html: v }).then(() => {
        confirmedRenderHtml = v;
        if (savingRevision === revision) savingRevision = 0;
      }).catch(() => {
        if (savingRevision !== revision) return;
        savingRevision = 0;
        defaultRenderHtml.value = confirmedRenderHtml;
        syncRenderHtmlToCurrent();
        globalError.value = 'HTML 渲染设置保存失败，已恢复上次保存的值。';
      });
    }, 300);
  }, { flush: 'sync' });

  registerRenderHtmlDefaultSink((v) => {
    confirmedRenderHtml = v;
    if (savingRevision) return;
    defaultRenderHtml.value = v;
    syncRenderHtmlToCurrent();
  });


  // ===== Agent 面板开合动作 =====
  // 语义分层:一次性的自动展开(生成开始时)与用户显式开合分开,避免「生成中
  // 面板被强行撑开、关闭按钮无效」的锁死体验(详见 AgentPanel.showPanel 与
  // chat.startStream 的调用点)。
  /** 用户显式展开:清除自动展开抑制(下一次生成仍可自动展开) */
  function openToolAuthorization(): void {
    callTraceOpen.value = false;
    // 当次授权需要及时响应，保留用户在普通生成时收起面板的偏好。
    agentPanelOpen.value = true;
  }
  function openAgentPanel(): void {
    agentPanelOpen.value = true;
    agentPanelAutoSuppressed.value = false;
  }
  /** 用户显式收起:记下抑制标记,本会话内生成不再自动展开 */
  function collapseAgentPanel(): void {
    agentPanelOpen.value = false;
    agentPanelAutoSuppressed.value = true;
  }
  /** 程序性收起(切换模式/移动端遮罩退让):只关闭面板,不置位用户主动抑制标记 */
  function hideAgentPanel(): void {
    agentPanelOpen.value = false;
  }
  /** 切换开合(桌面右缘竖条 / 顶栏开关 / 底部导航共用) */
  function toggleAgentPanel(): void {
    if (agentPanelOpen.value) collapseAgentPanel();
    else openAgentPanel();
  }
  /** 生成开始时的自动展开:用户已收起过则不再打扰 */
  function autoOpenAgentPanel(): void {
    if (agentPanelAutoSuppressed.value) return;
    agentPanelOpen.value = true;
  }
  /** 复位自动展开抑制(新建/切换会话时调用,语义为「本会话内不再自动弹」) */
  function resetAgentPanelAutoSuppress(): void {
    agentPanelAutoSuppressed.value = false;
  }

  // ===== 角色库置顶与排序偏好(Phase 3) =====
  type CharacterSortMode = 'default' | 'name' | 'recent';
  const PINNED_CHARS_KEY = 'kedai.pinnedCharacters';
  const CHAR_SORT_KEY = 'kedai.characterSort';

  function readPinnedCharacters(): string[] {
    try {
      const raw = localStorage.getItem(PINNED_CHARS_KEY);
      if (!raw) return [];
      const parsed = JSON.parse(raw);
      return Array.isArray(parsed) ? parsed.filter((x): x is string => typeof x === 'string') : [];
    } catch {
      return [];
    }
  }

  function readCharacterSortMode(): CharacterSortMode {
    try {
      const raw = localStorage.getItem(CHAR_SORT_KEY);
      if (raw === 'name' || raw === 'recent' || raw === 'default') return raw;
    } catch {
      // 忽略存储不可用
    }
    return 'default';
  }

  const pinnedCharacterIds = ref<string[]>(readPinnedCharacters());
  const characterSortMode = ref<CharacterSortMode>(readCharacterSortMode());

  function persistPinnedCharacters(ids: string[]): void {
    try {
      localStorage.setItem(PINNED_CHARS_KEY, JSON.stringify(ids));
    } catch {
      // 忽略存储配额错误
    }
  }

  function togglePinCharacter(characterId: string): void {
    if (!characterId) return;
    const exists = pinnedCharacterIds.value.includes(characterId);
    const next = exists
      ? pinnedCharacterIds.value.filter((id) => id !== characterId)
      : [characterId, ...pinnedCharacterIds.value];
    pinnedCharacterIds.value = next;
    persistPinnedCharacters(next);
  }

  function removePinnedCharacter(characterId: string): void {
    if (!pinnedCharacterIds.value.includes(characterId)) return;
    const next = pinnedCharacterIds.value.filter((id) => id !== characterId);
    pinnedCharacterIds.value = next;
    persistPinnedCharacters(next);
  }

  function setCharacterSortMode(mode: CharacterSortMode): void {
    characterSortMode.value = mode;
    try {
      localStorage.setItem(CHAR_SORT_KEY, mode);
    } catch {
      // 忽略存储不可用
    }
  }

  // ===== 思考强度快捷档位(默认/低/中/高;不发 0/none 防 400 Budget 0 报错) =====
  type ReasoningEffort = 'auto' | 'low' | 'medium' | 'high';
  const REASONING_EFFORT_KEY = 'kedai.reasoning-effort.v1';
  const REASONING_ORDER: readonly ReasoningEffort[] = ['auto', 'low', 'medium', 'high'];

  function readReasoningEffort(): ReasoningEffort {
    try {
      const raw = localStorage.getItem(REASONING_EFFORT_KEY);
      if (raw === 'low' || raw === 'medium' || raw === 'high' || raw === 'auto') return raw;
    } catch {
      // 忽略存储不可用
    }
    return 'auto';
  }

  const reasoningEffort = ref<ReasoningEffort>(readReasoningEffort());

  function setReasoningEffort(next: ReasoningEffort): void {
    reasoningEffort.value = next;
    try {
      localStorage.setItem(REASONING_EFFORT_KEY, next);
    } catch {
      // 忽略存储不可用
    }
  }

  function cycleReasoningEffort(): void {
    const idx = REASONING_ORDER.indexOf(reasoningEffort.value);
    setReasoningEffort(REASONING_ORDER[(idx + 1) % REASONING_ORDER.length]);
  }

  // ===== 前端 HTML / iframe 渲染深度（防手机长聊重前端卡卡顿，默认最近 5 楼） =====
  const HTML_RENDER_DEPTH_KEY = 'kedai.htmlRenderDepth';
  const VALID_HTML_DEPTHS: HtmlRenderDepth[] = [3, 5, 10, 0];

  function readHtmlRenderDepth(): HtmlRenderDepth {
    try {
      const raw = localStorage.getItem(HTML_RENDER_DEPTH_KEY);
      if (raw !== null) {
        const n = Number(raw);
        if (VALID_HTML_DEPTHS.includes(n as HtmlRenderDepth)) return n as HtmlRenderDepth;
      }
    } catch {
      // 忽略存储不可用
    }
    return 5;
  }

  const htmlRenderDepth = ref<HtmlRenderDepth>(readHtmlRenderDepth());

  function setHtmlRenderDepth(next: HtmlRenderDepth): void {
    htmlRenderDepth.value = next;
    try {
      localStorage.setItem(HTML_RENDER_DEPTH_KEY, String(next));
    } catch {
      // 忽略存储不可用
    }
  }

  // ===== 后台生成完成系统通知（默认开启；切后台/锁屏等待回复完成时推送提醒） =====
  const NOTIFY_REPLY_KEY = 'kedai.notifyOnBackgroundReply';
  function readNotifyOnBackgroundReply(): boolean {
    try {
      return localStorage.getItem(NOTIFY_REPLY_KEY) !== '0';
    } catch {
      return true;
    }
  }
  const notifyOnBackgroundReply = ref<boolean>(readNotifyOnBackgroundReply());
  function setNotifyOnBackgroundReply(next: boolean): void {
    notifyOnBackgroundReply.value = next;
    try {
      localStorage.setItem(NOTIFY_REPLY_KEY, next ? '1' : '0');
    } catch {
      // 忽略存储不可用
    }
    if (next && typeof Notification !== 'undefined' && Notification.permission === 'default') {
      void Notification.requestPermission().catch(() => {});
    }
  }

  /** 对话阅读排版（默认剧场书卷去气泡，告别传统聊天框同质化） */
  const CHAT_LAYOUT_KEY = 'kedai.chat-layout-style.v1';
  function readChatLayoutStyle(): ChatLayoutStyle {
    try {
      return localStorage.getItem(CHAT_LAYOUT_KEY) === 'bubble' ? 'bubble' : 'theater';
    } catch {
      return 'theater';
    }
  }
  const chatLayoutStyle = ref<ChatLayoutStyle>(readChatLayoutStyle());
  function applyChatLayoutAttr(style: ChatLayoutStyle): void {
    if (typeof document !== 'undefined') {
      document.documentElement.setAttribute('data-chat-style', style);
    }
  }
  applyChatLayoutAttr(chatLayoutStyle.value);
  function setChatLayoutStyle(next: ChatLayoutStyle): void {
    chatLayoutStyle.value = next;
    applyChatLayoutAttr(next);
    try {
      localStorage.setItem(CHAT_LAYOUT_KEY, next);
    } catch {
      // 忽略存储不可用
    }
  }

  /** 聊天正文文字大小（null = 默认响应式字号；12..24 = 用户自定义 px，转 rem 写入 --chat-font-size） */
  function readChatFontSize(): number | null {
    try {
      return normalizeChatFontSize(localStorage.getItem(CHAT_FONT_SIZE_KEY));
    } catch {
      return null;
    }
  }
  const chatFontSize = ref<number | null>(readChatFontSize());
  function applyChatFontSizeVar(size: number | null): void {
    if (typeof document === 'undefined') return;
    if (size === null) {
      document.documentElement.style.removeProperty('--chat-font-size');
    } else {
      document.documentElement.style.setProperty('--chat-font-size', chatFontSizeToRem(size));
    }
  }
  applyChatFontSizeVar(chatFontSize.value);
  function setChatFontSize(next: number | null): void {
    const normalized = normalizeChatFontSize(next);
    chatFontSize.value = normalized;
    applyChatFontSizeVar(normalized);
    try {
      if (normalized === null) {
        localStorage.removeItem(CHAT_FONT_SIZE_KEY);
      } else {
        localStorage.setItem(CHAT_FONT_SIZE_KEY, String(normalized));
      }
    } catch {
      // 忽略存储不可用
    }
  }

  return {
    settingsOpen,
    agentPanelOpen,
    agentPanelAutoSuppressed,
    openAgentPanel,
    openToolAuthorization,
    collapseAgentPanel,
    hideAgentPanel,
    toggleAgentPanel,
    autoOpenAgentPanel,
    resetAgentPanelAutoSuppress,
    openImageGallery,
    closeImageGallery,
    openBranchTree,
    closeBranchTree,
    openBookshelf,
    closeBookshelf,
    openCharacterHub,
    closeCharacterHub,
    openGroupChat,
    closeGroupChat,
    openPhoneSim,
    closePhoneSim,
    openMemory,
    openOptimize,
    worldBooksOpen,
    quickRepliesOpen,
    imageGalleryOpen,
    branchTreeOpen,
    bookshelfOpen,
    characterHubOpen,
    characterHubTargetId,
    characterHubTab,
    groupChatOpen,
    phoneSimOpen,
    audioOpen,
    importBundleOpen,
    scriptsOpen,
    macrosOpen,
    eventsOpen,
    optimizeOpen,
    memoryOpen,
    onboardingOpen,
    exitConfirmOpen,
    cancelExit,
    overlayOpen,
    splashDone,
    modalLoadError,
    dataLoadError,
    globalError,
    splitDataDirs,
    setSplitDataDirs,
    dismissSplitDataDirs,
    settingsNav,
    syncLanding,
    settingsRestore,
    // 阅读分区打开独立编辑器时保留来源表单、滚动及返回栈。
    readerSettingsSuspended: computed(() => settingsReturnTarget.value?.domain === 'reader'),
    openPanelFromSettings,
    cancelSettingsReturn,
    consumeSettingsRestore,
    requestSettingsClose,
    openSettingsIndex,
    openSettingsAt,
    openSettingsPanel,
    clearSettingsNav,
    callTraceOpen,
    renderHtml,
    defaultRenderHtml,
    renderHtmlOverrides,
    syncRenderHtmlToCurrent,
    setRenderHtml,
    toggleRenderHtml,
    removeRenderHtmlOverride,
    pinnedCharacterIds,
    characterSortMode,
    togglePinCharacter,
    removePinnedCharacter,
    setCharacterSortMode,
    reasoningEffort,
    setReasoningEffort,
    cycleReasoningEffort,
    htmlRenderDepth,
    setHtmlRenderDepth,
    notifyOnBackgroundReply,
    setNotifyOnBackgroundReply,
    chatLayoutStyle,
    setChatLayoutStyle,
    chatFontSize,
    setChatFontSize,
  };
});
