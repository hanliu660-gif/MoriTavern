<script setup lang="ts">
// 酒馆主入口。阅读器负责角色、消息与设置返回栈。
// 弹窗懒加载(前端性能优化):模态弹窗组件统一在 web/src/modals.ts 注册表声明,
// 首屏 bundle 不再包含其实现,首次打开对应弹窗时才加载 chunk;
// <Transition name="sv-modal"> 包裹与开合过渡语义不变(由注册表 v-for 派生)。
import { paletteId, prefersReducedMotion } from './theme';
import { defineAsyncComponent, nextTick, onMounted, onUnmounted, provide, ref, watch } from 'vue';
import { useAppStore } from './store';
import { getDataDirs } from './api/diagnostics';
import { lazyModal } from './asyncModal';
import { desktopCloseHandler } from './desktopClose';
import { showToast } from './composables/useFeedback';
import { requestTopDialogClose } from './composables/useDialogFocus';
import { MODALS, MODAL_FLAGS } from './modals';
import { consumeTutorialLink, shouldShowOnboarding } from './onboarding';
import { markFirstScreenReady } from './bootReady';
import { inTauri, isAndroidTauri, isDesktop } from './platform';
import { useExternalLinks } from './composables/useExternalLinks';
import { useKeepAlive } from './composables/useKeepAlive';
import { useReplyNotify } from './composables/useReplyNotify';
import { useAutoSync } from './composables/useAutoSync';
import { usePlaytimeTracker } from './composables/usePlaytimeTracker';
import { finishSafeBoot, initSafeModeGuard } from './composables/useSafeMode';
import { useUserPersona } from './composables/useUserPersona';
import { ensureTtsLoaded, toggleSpeakMessage, useTtsPlayer } from './composables/useTtsPlayer';
import { registerImageSlotsSyncHandler, useImageGenStore } from './stores/imageGen';
import ReaderEntrance from './components/ReaderEntrance.vue';
import SplashScreen from './components/SplashScreen.vue';
import { readerBreakpoint } from './components/reader/opening';
import { readerDocument } from './components/reader/startOpening';
import { stopReaderMotion } from './components/reader/openingScene';
import SplitDataDirsHint from './components/SplitDataDirsHint.vue';
import { createPluginBridge, PLUGINS } from './extensions/bootstrap';
import FeedbackHost from './components/FeedbackHost.vue';
import GlobalSelectEnhancer from './components/GlobalSelectEnhancer.vue';
import DataLoadNotice from './components/DataLoadNotice.vue';
import SafeModeBanner from './components/SafeModeBanner.vue';

// 音频播放器:右下角浮层,非首屏(默认收起为开关按钮),一并懒加载。
// 它是常驻浮层而非模态弹窗,故不进 modals.ts 注册表。
const AudioPlayer = lazyModal(() => import('./components/AudioPlayer.vue'), '音频播放器', 'audioOpen');
const QuickBarManagerModal = lazyModal(() => import('./components/QuickBarManagerModal.vue'), '快捷栏管理', 'quickBarManager');
/** 老用户升级后的数据位置强制弹窗(新用户由教程第二步选择;教程打开时本组件让位)。 */
const DataLocationGate = defineAsyncComponent(() => import('./components/DataLocationGate.vue'));
/** 全栈生图全屏灯箱 / 局部重绘画板 / 划词浮标（全部异步懒加载，首屏零体积） */
const ImageLightbox = defineAsyncComponent(() => import('./components/image-gen/ImageLightbox.vue'));
const ImageInpaintModal = defineAsyncComponent(() => import('./components/image-gen/ImageInpaintModal.vue'));
const SelectionIllustPill = defineAsyncComponent(() => import('./components/image-gen/SelectionIllustPill.vue'));

const Volume = defineAsyncComponent(() => import('./components/reader/Volume.vue'));
const store = useAppStore();
const loadStudioRoom = () => import('./components/extensions/StudioRoom.vue');
const plugins = createPluginBridge(store, loadStudioRoom);
provide(PLUGINS, plugins);
const pluginLayer = plugins.host;
const editor = plugins.editor;
const StudioRoom = defineAsyncComponent(loadStudioRoom);
const PluginSurface = defineAsyncComponent(() => import('./components/extensions/view/PluginSurface.vue'));
const PluginMediaPicker = defineAsyncComponent(() => import('./components/extensions/picker/PluginMediaPicker.vue'));
const reading = ref(true);
// 仅在安卓冷启动时保留独立收尾层，不能延长主界面的 inert 状态。
const androidReader = !store.splashDone && isAndroidTauri;
const opening = ref(androidReader);
// 安全模式直接交给真实阅读页，避免工具栏改变视口后飞行动画落点错位。
const safeBoot = initSafeModeGuard();
const animateOpening = !safeBoot && androidReader && window.innerWidth < readerBreakpoint && !prefersReducedMotion();
// 只跟随本次会话恢复。开屏超时、动画结束都不能代替这条信号。
const restoringChat = ref(androidReader || isDesktop);
const readerMounted = ref(false);
const readerUnavailable = ref(false);
// 木屋白天的胡桃木顶栏仍需浅色图标。
watch(() => paletteId.value === 'lodge', darkHeader => {
  const bars = (window as { KedaiSystemBars?: { setDarkHeader?: (value: boolean) => void } }).KedaiSystemBars;
  bars?.setDarkHeader?.(darkHeader);
}, { immediate: true });
provide('readerMode', reading);

function retireWindow(el: Element) {
  el.setAttribute('inert', '');
}
const imgStore = useImageGenStore();
const quickBarManagerOpen = ref(false);
const quickBarVisited = ref(false);
const quickBarAttempt = ref(0);
useReplyNotify();
useAutoSync();
const detachReaderActivity = usePlaytimeTracker();

/** 壳事件监听的注销句柄(listen 返回的 unlisten;未注册成功时为 null) */
let unlistenCloseRequested: (() => void) | null = null;
let released = false;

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
  store.hideAgentPanel();
}

/** 收起所有覆盖在主界面/设置之上的其他模态与浮层（保留新手引导与退出确认）。
 *  返回 true 表示实际关闭了至少一个其他界面，供手机底栏「设置」键判断是“收掉上层界面并直达设置”还是“再次点击收起设置”。 */
function closeTransientModals(): boolean {
  let closedAny = false;
  if (quickBarManagerOpen.value) {
    quickBarManagerOpen.value = false;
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

/** 阅读器入口统一处理导航弹窗的互斥。 */
function onNavSettings(): void {
  openSettingsFromNav();
}
function onOpenQuickBarManager(): void {
  quickBarVisited.value = true;
  quickBarManagerOpen.value = true;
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
  const closedOthers = closeTransientModals();
  if (closedOthers || !store.settingsOpen) store.openSettingsIndex();
  else store.requestSettingsClose();
}

/** 底部导航音频开关:开合音频播放器并收起抽屉 */
function toggleAudio(): void {
  closeDrawers();
  store.audioOpen = !store.audioOpen;
}

/**
 * Android 系统返回一次只收起一层。退出提示本身也可取消，
 * 只有弹窗中的退出按钮可以发出退出请求。
 * 壳已将系统返回交给本监听处理，避免 WebView 退回空白页。
 */
async function handleAndroidBack(): Promise<void> {
  if (store.exitConfirmOpen) {
    store.cancelExit();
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
  if (requestTopDialogClose()) return;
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
  if (store.settingsOpen) {
    store.requestSettingsClose();
    return;
  }
  if (store.agentPanelOpen) {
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

// 窗口关闭时先处理工作台草稿。常规退出、取消和原生兜底各有独立的确认。
async function registerCloseRequestListener(): Promise<void> {
  if (!inTauri) return;
  try {
    const { listen, emit } = await import('@tauri-apps/api/event');
    if (released) return;
    const handleClose = desktopCloseHandler(
      plugins,
      () => emit('kedai://close-cancelled'),
      () => { if (!released) store.exitConfirmOpen = true; },
      () => { if (!released) showToast('工作台尚未保存，请检查草稿后再退出。', 'error'); },
    );
    const off = await listen('kedai://close-requested', handleClose);
    if (released) off();
    else unlistenCloseRequested = off;
  } catch {
    console.debug('关闭确认事件监听未注册');
  }
}

/** 注销壳事件监听(存在才注销;未注册成功时为 null) */
function unregisterCloseRequestListener(): void {
  released = true;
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
  if (err.flag === 'quickBarManager') {
    quickBarAttempt.value++;
    onOpenQuickBarManager();
    return;
  }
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

/** Tauri(桌面/exe)环境检测:WebView2 中 location.hash 赋值会触发导航事件,
 * 深链接仅服务浏览器场景;桌面端跳过 hash 写入与清理(见 platform.ts)。 */

/** 消息正文/资源卡外链统一交给系统浏览器(Android 走原生桥,桌面走系统 opener)。
 *  内部自行 onMounted 注册 / onUnmounted 注销捕获阶段委托。 */
useExternalLinks();

/** 生成回复期间前台服务保活(仅 Android),防止切后台被冻结 */
useKeepAlive();

function shouldOpenSettings(): boolean {
  // 支持 #settings 与 ?settings=1 两种深链接(仅浏览器)
  return (
    window.location.hash === '#settings' ||
    new URLSearchParams(window.location.search).get('settings') === '1'
  );
}

function onHashChange(): void {
  if (shouldOpenSettings()) store.openSettingsIndex();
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
  }, (messageId) => {
    const target = messageId === undefined ? undefined : store.messages.find(m => m.id === messageId);
    const swipe = target?.extra?.swipe_id;
    return {
      characterId: store.currentCharacterId,
      sessionId: store.currentSessionId,
      revision: store.chatRevision,
      message: target && { content: target.content, swipe_index: typeof swipe === 'number' ? swipe : 0 },
    };
  });

  // P0 核心首屏加载：仅拉取首屏必需的角色/会话、设置与用户面具，其余网络与副功能延后到揭幕后
  const p0Settings = store.loadSettings();
  const characters = store.loadCharacters().finally(() => { restoringChat.value = false; });
  const p0Loads = [characters, p0Settings, useUserPersona().ensureLoaded()];
  void Promise.allSettled(p0Loads).then((results) => {
    // 阅读页恢复会话时会清理临时抽屉，首次链接在恢复完成后再打开。
    onHashChange();
    const failed = results.filter((r): r is PromiseRejectedResult => r.status === 'rejected');
    if (failed.length > 0) {
      console.error(`[kedai] 首屏核心加载 ${failed.length}/${p0Loads.length} 项失败`, failed.map((f) => f.reason));
    }
    void nextTick(() => {
      const ready = () => {
        markFirstScreenReady();
        finishSafeBoot();
        void plugins.afterReady();
      };
      // 桌面壳显示前可能暂停动画帧。此时 DOM 已更新，阅读页还会单独等输入区挂载。
      if (!isDesktop && typeof requestAnimationFrame === 'function') requestAnimationFrame(ready);
      else ready();
    });
  });

  if (store.splashDone) {
    runDeferredBootTasks();
  }
  // Android 真全面屏安全区兜底同步（与 theme-boot.js 双保险）
  try {
    const bars = (window as { KedaiSystemBars?: { getInsetsJson?: () => string } }).KedaiSystemBars;
    if (bars?.getInsetsJson) {
      const ins = JSON.parse(bars.getInsetsJson()) as { top?: number; right?: number; bottom?: number; left?: number; imeOpen?: boolean };
      if (typeof ins.top === 'number' && typeof ins.bottom === 'number') {
        for (const side of ['top', 'right', 'bottom', 'left'] as const) {
          if (typeof ins[side] === 'number') document.documentElement.style.setProperty('--kd-safe-' + side, ins[side] + 'px');
        }
        document.documentElement.classList.toggle('kd-ime-open', Boolean(ins.imeOpen));
      }
    }
  } catch { /* 非 Android 静默跳过 */ }
  window.addEventListener('hashchange', onHashChange);
  window.addEventListener('kedai:toggle-audio', toggleAudio);
  window.addEventListener('kedai:nav-settings', onNavSettings);
  window.addEventListener('kedai:open-quickbar-manager', onOpenQuickBarManager);
  window.addEventListener('kedai:open-modal', onOpenNamedModal);
  void registerBackButton();
  void registerCloseRequestListener();
});

onUnmounted(() => {
  plugins.release();
  finishSafeBoot();
  const reader = readerDocument();
  if (reader) stopReaderMotion(reader);
  window.removeEventListener('hashchange', onHashChange);
  window.removeEventListener('kedai:toggle-audio', toggleAudio);
  window.removeEventListener('kedai:nav-settings', onNavSettings);
  window.removeEventListener('kedai:open-quickbar-manager', onOpenQuickBarManager);
  window.removeEventListener('kedai:open-modal', onOpenNamedModal);
  unregisterCloseRequestListener();
});

watch(
  () => store.settingsOpen,
  (open) => {
    if (inTauri) return;
    // 阅读目录使用自己的返回栈。不要在分区打开时再次触发首页深链接。
    if (!open && window.location.hash === '#settings') {
      // 关闭时清除残留 hash(replaceState 不触发导航),避免刷新/重启后强制重开设置
      history.replaceState(null, '', window.location.pathname + window.location.search);
    }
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
 * 与设置深链接(`#settings`)同日出现时**教程优先**:教程在阅读器上层渲染，展开态盖住设置,用户看完教程再露出设置。
 */
watch(
  () => store.splashDone,
  (done) => {
    if (!done) return;
    runDeferredBootTasks();
    const replay = !inTauri && consumeTutorialLink(window.location.href, path =>
      window.history.replaceState(window.history.state, '', path));
    if (replay || shouldShowOnboarding(localStorage)) store.onboardingOpen = true;
  },
  { once: true },
);
</script>

<template>
  <!-- 启动动画 -->
  <SplashScreen
    v-if="!store.splashDone || opening"
    :desktop="isDesktop" :waiting-for-reader="!readerMounted && !readerUnavailable"
    :reader="androidReader" :themed="animateOpening" @finished="opening = false" />

  <!-- 主界面:启动动画期间也预挂载/预绘制,splash 只负责遮住它;
       否则 glass 主题的整套重型图层会在揭幕瞬间才首次挂载,形成启动卡顿。
       inert + aria-hidden 防止键盘/读屏在 splash 期间进入主界面。 -->
  <div
    class="sv-frame-col sv-app-enter reader-mode"
    :inert="!store.splashDone"
    :aria-hidden="!store.splashDone"
  >
    <SafeModeBanner />
    <!-- 全局错误条:数据加载失败(角色/会话/历史)与弹窗懒加载失败,均可重试 -->
    <DataLoadNotice />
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
    <ReaderEntrance :ready="readerMounted" @blocked="readerUnavailable = $event" @refresh="reloadPage">
      <Volume :restoring="restoringChat" @frame-ready="readerMounted = true" @vue:before-unmount="detachReaderActivity" />
    </ReaderEntrance>

    <Transition v-for="modal in MODALS" :key="modal.flag" name="sv-modal" @before-leave="retireWindow">
      <component
        :is="modal.component" v-if="isModalOpen(modal.flag)"
        v-bind="modal.flag === 'optimizeOpen' ? { reader: reading } : {}" />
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
    <Transition name="sv-modal" @before-leave="retireWindow">
      <QuickBarManagerModal v-if="quickBarVisited" :key="quickBarAttempt" :open="quickBarManagerOpen" @close="quickBarManagerOpen = false" />
    </Transition>
    <!-- 数据位置强制弹窗:老用户升级后/教程跳过时接管;新用户由教程第二步负责。
         放在所有模态之后,保证遮罩在最上层(不可关闭,必须选择)。 -->
    <DataLocationGate />
    <!-- 全局现代下拉选择器浮层（接管全仓原生 <select>，替代老旧系统灰黑框） -->
    <GlobalSelectEnhancer />
    <!-- 全局非阻塞 Toast 与确认/输入弹窗 -->
    <StudioRoom v-if="editor" />
    <PluginSurface v-if="pluginLayer" />
    <PluginMediaPicker v-if="pluginLayer" />
    <FeedbackHost />
  </div>
</template>

<style scoped>
/* 系统栏只由贴边的前景控件避让，主题层覆盖整个视口。 */
:global(:root) {
  --safe-top: var(--kd-safe-top, env(safe-area-inset-top, 0px));
  --safe-right: var(--kd-safe-right, env(safe-area-inset-right, 0px));
  --safe-bottom: var(--kd-safe-bottom, env(safe-area-inset-bottom, 0px));
  --safe-left: var(--kd-safe-left, env(safe-area-inset-left, 0px));
}
.sv-frame-col { position: relative; }
</style>
