<script setup lang="ts">
// 根组件:左侧功能区 + 中间消息区 + 右侧 Agent 抽屉 + 启动动画
// 弹窗懒加载(前端性能优化):模态弹窗组件统一在 web/src/modals.ts 注册表声明,
// 首屏 bundle 不再包含其实现,首次打开对应弹窗时才加载 chunk;
// <Transition name="sv-modal"> 包裹与开合过渡语义不变(由注册表 v-for 派生)。
import { defineAsyncComponent, nextTick, onMounted, onUnmounted, ref, watch } from 'vue';
import { useAppStore } from './store';
import { getDataDirs } from './api/diagnostics';
import { lazyModal } from './asyncModal';
import { lazyMain } from './asyncMain';
import { MODALS, MODAL_FLAGS } from './modals';
import { shouldShowOnboarding } from './onboarding';
import { markFirstScreenReady } from './bootReady';
import { inTauri } from './platform';
import { useExternalLinks } from './composables/useExternalLinks';
import { useKeepAlive } from './composables/useKeepAlive';
import { useReplyNotify } from './composables/useReplyNotify';
import { useAutoSync } from './composables/useAutoSync';
import { usePlaytimeTracker } from './composables/usePlaytimeTracker';
import { initSafeModeGuard } from './composables/useSafeMode';
import { useUserPersona } from './composables/useUserPersona';
import { ensureTtsLoaded, toggleSpeakMessage, useTtsPlayer } from './composables/useTtsPlayer';
import { registerImageSlotsSyncHandler, useImageGenStore } from './stores/imageGen';
import { showToast } from './composables/useFeedback';
import Sidebar from './components/Sidebar.vue';
import AgentPanel from './components/AgentPanel.vue';
import SplashScreen from './components/SplashScreen.vue';
import SplitDataDirsHint from './components/SplitDataDirsHint.vue';
import FeedbackHost from './components/FeedbackHost.vue';
import GlobalSelectEnhancer from './components/GlobalSelectEnhancer.vue';
import SafeModeBanner from './components/SafeModeBanner.vue';

// 主区两模式(UIVIS-3/UI-C2):此前是静态 import,首屏 bundle 里含着任务台的整块实现;
// 改为按模式懒加载 + 统一的加载骨架,chunk 未到位时主区不再是纯空白。
// 注意:两者仍由 <Transition mode="out-in"> 切换,key 保持不变(切换语义不变)。
const ChatWindow = lazyMain(() => import('./components/ChatWindow.vue'));
const TaskBoard = lazyMain(() => import('./components/TaskBoard.vue'));

// 音频播放器:右下角浮层,非首屏(默认收起为开关按钮),一并懒加载。
// 它是常驻浮层而非模态弹窗,故不进 modals.ts 注册表。
const AudioPlayer = lazyModal(() => import('./components/AudioPlayer.vue'), '音频播放器', 'audioOpen');
/** 移动端酒馆快捷工具箱抽屉（懒加载，首屏零体积） */
const MobileToolboxSheet = defineAsyncComponent(() => import('./components/MobileToolboxSheet.vue'));
/** 自定义快捷栏管理弹窗 & 扩展小挂件弹窗（按需懒加载，首屏零体积） */
const QuickBarManagerModal = defineAsyncComponent(() => import('./components/QuickBarManagerModal.vue'));
const ExtensionWidgetModal = defineAsyncComponent(() => import('./components/ExtensionWidgetModal.vue'));
/** 老用户升级后的数据位置强制弹窗(新用户由教程第二步选择;教程打开时本组件让位)。 */
const DataLocationGate = defineAsyncComponent(() => import('./components/DataLocationGate.vue'));
/** 全栈生图全屏灯箱 / 局部重绘画板 / 划词浮标（全部异步懒加载，首屏零体积） */
const ImageLightbox = defineAsyncComponent(() => import('./components/image-gen/ImageLightbox.vue'));
const ImageInpaintModal = defineAsyncComponent(() => import('./components/image-gen/ImageInpaintModal.vue'));
const SelectionIllustPill = defineAsyncComponent(() => import('./components/image-gen/SelectionIllustPill.vue'));

const store = useAppStore();
const imgStore = useImageGenStore();
const toolboxOpen = ref(false);
const quickBarManagerOpen = ref(false);
const quickWidgetOpen = ref(false);
const quickWidgetId = ref<string | null>(null);
initSafeModeGuard();
useReplyNotify();
useAutoSync();
usePlaytimeTracker();

/** 壳事件监听的注销句柄(listen 返回的 unlisten;未注册成功时为 null) */
let unlistenCloseRequested: (() => void) | null = null;

/** 动态 flag 访问的统一收口:ModalDecl.flag 是运行期字符串,无法静态索引 store,
 *  故只在此处做一次类型放宽(而非每个使用点各自断言);合法 flag 集合由
 *  web/src/modals.ts 单点定义,并由 web/src/modals.test.ts 元测试锁定。 */
const storeFlags = store as unknown as Record<string, boolean | undefined>;

/** 按 flag 名读弹窗开关(渲染与返回键共用同一来源)。 */
function isModalOpen(flag: string): boolean {
  return storeFlags[flag] === true;
}

/** 窄屏(<768px)判定:抽屉与底部导航仅在窄屏有意义。
 *  用 matchMedia 而非 CSS 之外的 UA 嗅探:桌面端该查询恒为 false,行为与改动前一致。 */
const narrowViewport = typeof window !== 'undefined' && typeof window.matchMedia === 'function'
  ? window.matchMedia('(max-width: 767px)')
  : null;

/** 收起全部移动端抽屉(遮罩点击、切换模式、打开设置时调用)。
 *  Agent 面板走 hideAgentPanel(程序性退让,不置用户主动抑制标记,不锁死后续自动展开)。 */
function closeDrawers(): void {
  store.sidebarOpen = false;
  toolboxOpen.value = false;
  store.hideAgentPanel();
}

/** 收起所有覆盖在主界面/设置之上的其他模态与浮层（保留新手引导与退出确认）。
 *  返回 true 表示实际关闭了至少一个其他界面，供手机底栏「设置」键判断是“收掉上层界面并直达设置”还是“再次点击收起设置”。 */
function closeTransientModals(opts: { keepSettings?: boolean } = {}): boolean {
  let closedAny = false;
  if (quickBarManagerOpen.value) {
    quickBarManagerOpen.value = false;
    closedAny = true;
  }
  if (quickWidgetOpen.value) {
    quickWidgetOpen.value = false;
    closedAny = true;
  }
  if (imgStore.inpaintTarget) {
    imgStore.closeInpaint();
    closedAny = true;
  }
  if (imgStore.lightbox) {
    imgStore.closeLightbox();
    closedAny = true;
  }
  for (const key of MODAL_FLAGS) {
    if (key === 'onboardingOpen' || key === 'exitConfirmOpen') continue;
    if (opts.keepSettings && key === 'settingsOpen') continue;
    if (storeFlags[key]) {
      storeFlags[key] = false;
      closedAny = true;
    }
  }
  if (storeFlags['audioOpen']) {
    storeFlags['audioOpen'] = false;
    closedAny = true;
  }
  if (typeof window !== 'undefined') {
    const ev = new CustomEvent('kedai:close-local-modals', { cancelable: true });
    window.dispatchEvent(ev);
    if (ev.defaultPrevented) closedAny = true;
  }
  return closedAny;
}

/** 底部导航抽屉互斥开合:开一个时收起另一个以及遮挡的全屏模态,避免两层抽屉/全屏页叠加。
 *  Agent 抽屉走 toggleAgentPanel(收起时记抑制,生成不会再自动弹);左栏为程序性退让。 */
function toggleDrawer(which: 'sidebar' | 'agent'): void {
  closeTransientModals();
  if (which === 'sidebar') {
    const next = !store.sidebarOpen;
    store.hideAgentPanel();
    store.sidebarOpen = next;
  } else {
    store.sidebarOpen = false;
    store.toggleAgentPanel();
  }
}

/** 顶栏手机按钮事件回调（替代已移除的底部四大金刚导航栏） */
function onNavSidebar(): void {
  toolboxOpen.value = false;
  toggleDrawer('sidebar');
}
function onNavToolbox(): void {
  store.sidebarOpen = false;
  store.hideAgentPanel();
  toolboxOpen.value = !toolboxOpen.value;
}
function onNavAgent(): void {
  toolboxOpen.value = false;
  toggleDrawer('agent');
}
function onNavSettings(): void {
  toolboxOpen.value = false;
  openSettingsFromNav();
}
function onOpenQuickBarManager(): void {
  toolboxOpen.value = false;
  quickBarManagerOpen.value = true;
}
function onOpenWidget(ev: Event): void {
  const id = (ev as CustomEvent<string>).detail;
  if (!id || typeof id !== 'string') return;
  toolboxOpen.value = false;
  quickWidgetId.value = id;
  quickWidgetOpen.value = true;
}
function onOpenNamedModal(ev: Event): void {
  const flag = (ev as CustomEvent<string>).detail;
  if (!flag || !MODAL_FLAGS.includes(flag as (typeof MODAL_FLAGS)[number])) return;
  closeDrawers();
  storeFlags[flag] = true;
}

/** 从底部导航点击「设置」:
 *  1) 先收起抽屉与任何压在设置上层的其他界面（世界书/小手机/画廊/导入/灯箱/作者注/透视镜等）；
 *  2) 若刚才收掉了上层其他界面 → 一步直达综合设置（哪怕设置之前被压在底层）；
 *  3) 若当前已在综合设置且无上层遮挡 → 再次点击即收起综合设置，与左侧三键交互统一。 */
function openSettingsFromNav(): void {
  closeDrawers();
  const closedOthers = closeTransientModals({ keepSettings: true });
  store.settingsOpen = closedOthers ? true : !store.settingsOpen;
}

/** 底部导航音频开关:开合音频播放器并收起抽屉 */
function toggleAudio(): void {
  closeDrawers();
  store.audioOpen = !store.audioOpen;
}

/**
 * 请求退出应用(Android 侧:发 kedai://exit-app,壳收到后结束进程)。
 * 桌面侧不使用本函数(桌面退出走壳的窗口关闭流程 + ExitGuard 兜底)。
 */
async function requestExit(): Promise<void> {
  try {
    const { emit } = await import('@tauri-apps/api/event');
    await emit('kedai://exit-app');
  } catch (e) {
    // 事件送不出去时如实告知,而不是留一个点了没反应的退出
    console.warn('[kedai] 退出请求发送失败', e);
    showToast('退出请求发送失败，请手动关闭应用', 'error');
  }
}

/**
 * Android 返回键处理(桌面端不触发)。
 *
 * 曾有的问题:壳的初始 URL 是 about:blank,导航到 http://127.0.0.1:<port>/ 后
 * WebView 历史里有两条记录,系统返回键会退回 about:blank —— 表现为整页白屏且无法恢复。
 *
 * 处理顺序(符合 Android 习惯):
 *   0) **退出确认弹窗已打开 → 直接退出**(2026-09-17 新增:对齐桌面 ExitGuard 的
 *      「再按一次即退出」兜底;此前弹窗开着时再按返回键只是关掉弹窗,想退出必须
 *      重新按两次,且没有任何提示告诉用户「再按一次就能退」);
 *   1) 有其它打开的弹窗 → 关掉最上层的那个(MODAL_FLAGS 按渲染逆序,先关最上层);
 *   2) 有打开的抽屉 → 收起;
 *   3) 都没有 → 弹出退出确认弹窗(与桌面端「关闭窗口」同一个弹窗,两平台语义一致;
 *      此前是直接退出,误触返回键即丢未保存内容)。
 *
 * 注意第 0 步必须在逆序循环**之前**:exitConfirmOpen 本身也在 MODAL_FLAGS 里,
 * 若先进循环就只会关掉弹窗(旧行为)。
 *
 * 注册本监听后,壳不再自行处理返回键(见 AppPlugin 的 hasListener 分支)。
 */
async function handleAndroidBack(): Promise<void> {
  // 0) 退出确认已打开:第二次返回键 = 确认退出(与桌面二次关闭同语义)
  if (store.exitConfirmOpen) {
    void requestExit();
    return;
  }
  // 0.5) 顶层全屏生图浮层(局部涂抹重绘 > 摄影展灯箱),优先于底部弹窗关闭
  if (imgStore.inpaintTarget) {
    imgStore.closeInpaint();
    return;
  }
  if (imgStore.lightbox) {
    imgStore.closeLightbox();
    return;
  }
  // 0.6) 局部弹出菜单/底板(模型选择底板、路由体检浮层等),谁展开谁拦截
  if (typeof window !== 'undefined') {
    const ev = new CustomEvent('kedai:back', { cancelable: true });
    window.dispatchEvent(ev);
    if (ev.defaultPrevented) return;
  }
  if (quickWidgetOpen.value) {
    quickWidgetOpen.value = false;
    return;
  }
  if (quickBarManagerOpen.value) {
    quickBarManagerOpen.value = false;
    return;
  }
  // 弹窗 flag 集合单点定义在 web/src/modals.ts;逆序即「后声明者在上层」
  for (let i = MODAL_FLAGS.length - 1; i >= 0; i--) {
    const key = MODAL_FLAGS[i];
    if (storeFlags[key]) {
      storeFlags[key] = false;
      return;
    }
  }
  if (toolboxOpen.value || store.sidebarOpen || store.agentPanelOpen) {
    closeDrawers();
    return;
  }
  if (store.audioOpen) {
    store.audioOpen = false;
    return;
  }
  // 无处可退 → 打开退出确认弹窗(与桌面端「关闭窗口」走同一个弹窗,两平台语义一致)。
  // 此前是直接 emit 退出,误触返回键即丢未保存内容,且与桌面需二次确认的行为不一致。
  store.exitConfirmOpen = true;
}

/**
 * 监听壳下发的「用户点了窗口关闭」(仅桌面)。
 *
 * 这是本仓库前端第一处 `listen`(其余原生桥都是「前端 emit → 原生执行」单向):
 * 关闭确认要出前端至上主义样式,而 Tauri 的 window.dialog() 是 Windows MessageBox,
 * 外观不受前端 CSS 影响,故改为「壳 prevent_close + 下发事件 → 前端自绘弹窗」。
 * 必须在 onUnmounted 注销:否则热更新/重挂载会累积监听器,一次关闭弹出多个确认框。
 */
async function registerCloseRequestListener(): Promise<void> {
  if (!inTauri) return;
  try {
    const { listen } = await import('@tauri-apps/api/event');
    unlistenCloseRequested = await listen('kedai://close-requested', () => {
      store.exitConfirmOpen = true;
    });
  } catch (e) {
    // 非桌面平台或 API 不可用时静默忽略:桌面壳另有二次关闭兜底,窗口仍关得掉
    console.debug('[kedai] 关闭确认事件监听未注册', e);
  }
}

/** 注销壳事件监听(存在才注销;未注册成功时为 null) */
function unregisterCloseRequestListener(): void {
  const off = unlistenCloseRequested;
  unlistenCloseRequested = null;
  if (!off) return;
  try {
    off();
  } catch (e) {
    console.warn('[kedai] 关闭确认事件注销失败', e);
  }
}

/** 仅在 Android WebView 内注册返回键监听(桌面端该事件不会触发,注册本身也无副作用) */
async function registerBackButton(): Promise<void> {
  if (!inTauri) return;
  try {
    const { onBackButtonPress } = await import('@tauri-apps/api/app');
    await onBackButtonPress(() => {
      void handleAndroidBack();
    });
  } catch (e) {
    // 非 Android 平台或 API 不可用时静默忽略:返回键走系统默认行为即可
    console.debug('[kedai] 返回键监听未注册(非 Android 或不可用)', e);
  }
}

/** 弹窗懒加载失败后的手动重试:关掉再重开对应面板开关,触发 chunk 重新加载 */
async function retryModalLoad(): Promise<void> {
  const err = store.modalLoadError;
  if (!err) return;
  store.modalLoadError = null;
  store.cancelSettingsReturn();
  storeFlags[err.flag] = false;
  await nextTick();
  storeFlags[err.flag] = true;
}

/** 面板 chunk 加载失败后的兜底恢复:整页刷新重新拉取 index.html(带最新 chunk hash)。
 *  旧页面缓存引用已不存在的旧 chunk 时,「重试」必然继续失败,只有整页刷新能恢复。 */
function reloadPage(): void {
  store.modalLoadError = null;
  if (typeof window !== 'undefined') window.location.reload();
}

/** 数据加载失败后的手动重试:重新拉角色列表(内部会级联恢复会话与历史) */
async function retryDataLoad(): Promise<void> {
  store.dataLoadError = null;
  await store.loadCharacters();
}

/** Tauri(桌面/exe)环境检测:WebView2 中 location.hash 赋值会触发导航事件,
 * 深链接仅服务浏览器场景;桌面端跳过 hash 写入与清理(见 platform.ts)。 */

/** 消息正文/资源卡外链统一交给系统浏览器(Android 走原生桥,桌面走系统 opener)。
 *  内部自行 onMounted 注册 / onUnmounted 注销捕获阶段委托。 */
useExternalLinks();

/** 长任务前台服务保活(仅 Android):生成/任务进行中启停,防止切后台被冻结 */
useKeepAlive();

function shouldOpenSettings(): boolean {
  // 支持 #settings 与 ?settings=1 两种深链接(仅浏览器)
  return (
    window.location.hash === '#settings' ||
    new URLSearchParams(window.location.search).get('settings') === '1'
  );
}

function onHashChange(): void {
  if (shouldOpenSettings()) store.settingsOpen = true;
}

function runAfterIdle(task: () => void): void {
  if (typeof window === 'undefined') {
    task();
    return;
  }
  const ric = (window as { requestIdleCallback?: (cb: () => void, opts?: { timeout: number }) => number })
    .requestIdleCallback;
  if (typeof ric === 'function') {
    ric(task, { timeout: 300 });
  } else {
    setTimeout(task, 60);
  }
}

let deferredBootStarted = false;
function runDeferredBootTasks(): void {
  if (deferredBootStarted) return;
  deferredBootStarted = true;
  runAfterIdle(() => {
    // P1 延后启动任务：在首屏丝滑揭幕后静默拉取，不再抢占冷启动首帧主线程
    const secondaryLoads = [store.testConnection(), store.loadModel(), store.loadModels()];
    void imgStore.ensureLoaded();
    void ensureTtsLoaded();
    void Promise.allSettled(secondaryLoads).then((results) => {
      const failed = results.filter((r): r is PromiseRejectedResult => r.status === 'rejected');
      if (failed.length > 0) {
        console.error(`[kedai] 后台连接/模型加载 ${failed.length}/${secondaryLoads.length} 项失败`, failed.map((f) => f.reason));
      }
    });
    // DB-7 双库分叉提示:独立探测,失败不计入启动错误
    void getDataDirs()
      .then((report) => store.setSplitDataDirs(report))
      .catch((e: unknown) => {
        console.warn('[kedai] 数据目录分叉检测不可用', e);
      });
  });
}

onMounted(() => {
  // 全栈生图消息插画槽位同步回调先注册（零 I/O 开销）
  registerImageSlotsSyncHandler((sessionId, messageId, slots) => {
    store.setMessageGeneratedImages(sessionId, messageId, slots);
  });

  // P0 核心首屏加载：仅拉取首屏必需的角色/会话、设置与用户面具，其余网络与副功能延后到揭幕后
  const p0Settings = store.loadSettings().then(() => {
    if (store.appMode === 'task') {
      void store.loadTasks().then(() => store.restoreSelectedTask());
      void store.loadGlobalTaskUsage();
      store.startTaskEvents();
    }
  });
  const p0Loads = [store.loadCharacters(), p0Settings, useUserPersona().ensureLoaded()];
  void Promise.allSettled(p0Loads).then((results) => {
    const failed = results.filter((r): r is PromiseRejectedResult => r.status === 'rejected');
    if (failed.length > 0) {
      console.error(`[kedai] 首屏核心加载 ${failed.length}/${p0Loads.length} 项失败`, failed.map((f) => f.reason));
    }
    void nextTick(() => {
      if (typeof requestAnimationFrame === 'function') {
        requestAnimationFrame(() => markFirstScreenReady());
      } else {
        markFirstScreenReady();
      }
    });
  });

  if (store.splashDone) {
    runDeferredBootTasks();
  }
  if (shouldOpenSettings()) store.settingsOpen = true;
  // Android 真全面屏安全区兜底同步（与 theme-boot.js 双保险）
  try {
    const bars = (window as { KedaiSystemBars?: { getInsetsJson?: () => string } }).KedaiSystemBars;
    if (bars?.getInsetsJson) {
      const ins = JSON.parse(bars.getInsetsJson()) as { top?: number; bottom?: number; imeOpen?: boolean };
      if (typeof ins.top === 'number' && typeof ins.bottom === 'number') {
        document.documentElement.style.setProperty('--kd-safe-top', `${ins.top}px`);
        document.documentElement.style.setProperty('--kd-safe-bottom', `${ins.bottom}px`);
        document.documentElement.classList.toggle('kd-ime-open', Boolean(ins.imeOpen));
      }
    }
  } catch { /* 非 Android 静默跳过 */ }
  window.addEventListener('hashchange', onHashChange);
  window.addEventListener('kedai:toggle-audio', toggleAudio);
  window.addEventListener('kedai:nav-sidebar', onNavSidebar);
  window.addEventListener('kedai:nav-toolbox', onNavToolbox);
  window.addEventListener('kedai:nav-agent', onNavAgent);
  window.addEventListener('kedai:nav-settings', onNavSettings);
  window.addEventListener('kedai:open-quickbar-manager', onOpenQuickBarManager);
  window.addEventListener('kedai:open-widget', onOpenWidget);
  window.addEventListener('kedai:open-modal', onOpenNamedModal);
  void registerBackButton();
  void registerCloseRequestListener();
});

onUnmounted(() => {
  window.removeEventListener('hashchange', onHashChange);
  window.removeEventListener('kedai:toggle-audio', toggleAudio);
  window.removeEventListener('kedai:nav-sidebar', onNavSidebar);
  window.removeEventListener('kedai:nav-toolbox', onNavToolbox);
  window.removeEventListener('kedai:nav-agent', onNavAgent);
  window.removeEventListener('kedai:nav-settings', onNavSettings);
  window.removeEventListener('kedai:open-quickbar-manager', onOpenQuickBarManager);
  window.removeEventListener('kedai:open-widget', onOpenWidget);
  window.removeEventListener('kedai:open-modal', onOpenNamedModal);
  unregisterCloseRequestListener();
});

watch(
  () => store.settingsOpen,
  (open) => {
    if (inTauri) return;
    if (open) {
      window.location.hash = 'settings';
    } else if (window.location.hash === '#settings') {
      // 关闭时清除残留 hash(replaceState 不触发导航),避免刷新/重启后强制重开设置
      history.replaceState(null, '', window.location.pathname + window.location.search);
    }
  },
);

/** 移动端:选中角色后自动收起角色库抽屉(角色已切好,继续占屏反而挡住对话) */
watch(
  () => store.currentCharacterId,
  () => {
    if (narrowViewport?.matches) store.sidebarOpen = false;
  },
);

/** 移动端:打开任意模态弹窗时收起抽屉,避免抽屉残留在弹窗之下 */
watch(
  () => store.settingsOpen,
  (open) => {
    if (open && narrowViewport?.matches) closeDrawers();
  },
);

/** Phase 3.2: 开启「回复完成后自动朗读」时，主模型回复落库自动播放最新一条助手消息 */
const { ttsAutoPlay } = useTtsPlayer();
let lastAutoSpokenId = 0;
watch(
  () => store.generating,
  (gen, prev) => {
    if (!prev || gen || !ttsAutoPlay.value) return;
    const last = store.messages[store.messages.length - 1];
    if (!last || last.role !== 'assistant' || last.id <= 0 || last.id === lastAutoSpokenId) return;
    if (!last.content.trim()) return;
    lastAutoSpokenId = last.id;
    void toggleSpeakMessage(last.id, last.content, store.currentCharacterName || undefined);
  },
);

/**
 * 首启引导(2026-09-27):启动动画结束后判定一次,无「已完成」标记即弹新手教程。
 *
 * 挂点选 splash 之后而不是 onMounted:`splashDone` 是**纯内存态**(uiPrefs 里不持久化),
 * 每次启动都会重放,故这里是天然的「每次启动判一次」位置;教程也因此不与启动动画叠加。
 * 与设置深链接(`#settings`)同日出现时**教程优先**:它在 modals.ts 里声明在 settingsOpen
 * 之后 = 渲染在上层,展开态盖住设置,用户看完教程再露出设置。
 */
watch(
  () => store.splashDone,
  (done) => {
    if (!done) return;
    runDeferredBootTasks();
    if (shouldShowOnboarding(localStorage)) store.onboardingOpen = true;
  },
  { once: true },
);
</script>

<template>
  <SafeModeBanner />
  <!-- 启动动画 -->
  <SplashScreen v-if="!store.splashDone" />

  <!-- 主界面:启动动画期间也预挂载/预绘制,splash 只负责遮住它;
       否则 glass 主题的整套重型图层会在揭幕瞬间才首次挂载,形成启动卡顿。
       inert + aria-hidden 防止键盘/读屏在 splash 期间进入主界面。 -->
  <div
    class="sv-frame-col sv-app-enter"
    :inert="!store.splashDone"
    :aria-hidden="!store.splashDone"
  >
    <!-- 全局错误条:数据加载失败(角色/会话/历史)与弹窗懒加载失败,均可重试 -->
    <div v-if="store.dataLoadError" class="sv-global-error" role="alert">
      <span class="sv-global-error-text">{{ store.dataLoadError }}</span>
      <button class="sv-btn ghost sv-btn-sm" @click="retryDataLoad">重试</button>
      <button class="sv-btn ghost sv-btn-sm" @click="store.dataLoadError = null">关闭</button>
    </div>
    <!-- 未捕获异常兜底(计划批次 5.1):只给「关闭」——异常没有对应的重试动作,
         给重试按钮会让用户以为点一下能修复,而实际只有刷新页面可能有用 -->
    <div v-if="store.globalError" class="sv-global-error" role="alert">
      <span class="sv-global-error-text">界面出现未捕获异常：{{ store.globalError }}</span>
      <button class="sv-btn ghost sv-btn-sm" @click="store.globalError = null">关闭</button>
    </div>
    <div v-if="store.modalLoadError" class="sv-global-error" role="alert">
      <span class="sv-global-error-text">「{{ store.modalLoadError.name }}」面板加载失败(前端已更新，需刷新页面)</span>
      <button class="sv-btn ghost sv-btn-sm" @click="reloadPage">刷新页面</button>
      <button class="sv-btn ghost sv-btn-sm" @click="retryModalLoad">重试</button>
      <button class="sv-btn ghost sv-btn-sm" @click="store.modalLoadError = null">关闭</button>
    </div>
    <!-- 双库分叉提示(DB-7):另一套数据目录也有用户数据。
         用 info 条而非错误条——当前这套库本身是好的,只是同一台机器上还有另一套
         在写,用户在那边写的聊天在本实例里**看不到**。展示细节见组件内注释。 -->
    <SplitDataDirsHint
      v-if="store.splitDataDirs"
      :notice="store.splitDataDirs"
      @dismiss="store.dismissSplitDataDirs()"
    />
    <div class="sv-body">
      <!-- 左侧功能区(桌面常驻;移动端为覆盖式抽屉,由底部导航「角色」开合) -->
      <Sidebar />
      <!-- 中间消息区(固定,不可关闭):角色扮演模式 = 聊天,任务模式 = 任务工作台。
           用 <Transition mode="out-in"> 让两模式切换先淡出旧视图再淡入新视图。 -->
      <div class="sv-main">
        <Transition :name="store.appMode === 'task' ? 'sv-mode-forward' : 'sv-mode-back'" mode="out-in">
          <ChatWindow v-if="store.appMode === 'roleplay'" key="roleplay" />
          <TaskBoard v-else key="task" />
        </Transition>
      </div>
      <!-- 右侧 Agent 区(抽屉,默认收起;两种模式共用,内容按模式映射:角色扮演 = 推理链/工具,任务 = 计划/子任务;
           面板合并:原独立「调用情况」面板收编为其内部 tab,由 AgentPanel 内嵌 CallTracePanel 承载) -->
      <AgentPanel />

      <!-- 移动端抽屉遮罩:点击空白处收起当前抽屉(桌面端由 CSS 隐藏)。
           2026-10-02 UIP-9:遮罩随抽屉一起淡入淡出(原为瞬时出现)。
           **必须放在 .sv-body 内**(2026-11-06 修复):.sv-body 带 z-index:1 形成层叠上下文,
           抽屉(z=52)被困在其中;遮罩若留在 .sv-body 外,其 z=51 会压在整个 .sv-body 之上,
           表现为抽屉虽然可见却完全无法点击(点哪儿都命中遮罩并立即收起)。
           同层后 z 序恢复为「主内容 < 遮罩(51) < 抽屉(52)」。 -->
      <Transition name="sv-fade">
        <div
          v-if="store.sidebarOpen || store.agentPanelOpen"
          class="sv-drawer-backdrop"
          aria-hidden="true"
          @click="closeDrawers"
        />
      </Transition>
    </div>

    <!-- 移动端已将导航整合至顶栏（释放底部阅读与输入空间，不再常驻底部四大金刚导航栏） -->
    <MobileToolboxSheet
      :open="toolboxOpen"
      @close="toolboxOpen = false"
      @before-open="closeTransientModals()"
    />

    <!-- 各模态弹窗:统一 <Transition name="sv-modal"> 开合过渡。
         列表/组件/顺序均来自 web/src/modals.ts 单点注册表(声明顺序 = 渲染顺序,
         后声明者叠在上层);Android 返回键按同表逆序关闭。 -->
    <Transition v-for="modal in MODALS" :key="modal.flag" name="sv-modal">
      <component :is="modal.component" v-if="isModalOpen(modal.flag)" />
    </Transition>

    <!-- 音频播放器浮层（由聊天顶栏 ⋯ 菜单呼出，不再占常驻输入栏或手机底栏空间） -->
    <Transition name="sv-pop">
      <AudioPlayer v-if="store.audioOpen" class="sv-audio-float" />
    </Transition>
    <!-- 全栈生图浮层：划词浮标 / 全屏摄影展灯箱 / 局部涂抹重绘画板 -->
    <Transition name="sv-pop">
      <SelectionIllustPill v-if="imgStore.enabled" />
    </Transition>
    <Transition name="sv-modal">
      <ImageLightbox v-if="imgStore.lightbox" />
    </Transition>
    <Transition name="sv-modal">
      <ImageInpaintModal v-if="imgStore.inpaintTarget" />
    </Transition>
    <Transition name="sv-modal">
      <QuickBarManagerModal :open="quickBarManagerOpen" @close="quickBarManagerOpen = false" />
    </Transition>
    <Transition name="sv-modal">
      <ExtensionWidgetModal
        :open="quickWidgetOpen"
        :extension-id="quickWidgetId"
        @close="quickWidgetOpen = false"
      />
    </Transition>

    <!-- 数据位置强制弹窗:老用户升级后/教程跳过时接管;新用户由教程第二步负责。
         放在所有模态之后,保证遮罩在最上层(不可关闭,必须选择)。 -->
    <DataLocationGate />
    <!-- 全局现代下拉选择器浮层（接管全仓原生 <select>，替代老旧系统灰黑框） -->
    <GlobalSelectEnhancer />
    <!-- 全局非阻塞 Toast 与确认/输入弹窗 -->
    <FeedbackHost />
  </div>
</template>

<style scoped>
.sv-frame-col { position: relative; }
.sv-body { position: relative; z-index: 1; }
</style>
