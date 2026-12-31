<script setup lang="ts">
// 渲染面板宿主(消息画布容器,阶段五 5b,TH-render 等价物):
// 承载 v-html 注入的渲染面板所需的宿主侧行为——
//  1) 水合:面板 iframe 加载后,宿主经 postMessage 投递面板 HTML(ready/boot 双向认证 +
//     超时兜底);面板内 parent.postMessage 上报 {type:'kd-panel-resize', height} 时调整
//     iframe 高度;{type:'kd-panel-event'} 走 console 记录(扩展位)。
//  2) 折叠/展开:收起 = 隐藏 iframe 并展示代码块原文,展开 = 恢复 iframe(已注入的宿主
//     文档保留,无需重新投递)。
// 面板 DOM 由 ChatMessageItem 以 v-html 字符串注入,无法逐按钮模板绑定,故点击处理
// 以 @click 绑定在本组件根元素上(closest 委托):随组件卸载自动移除,重渲染不丢。
// (自 ChatWindow 拆出:原为 scrollArea 上手动 addEventListener 的全局委托,语义不变。)
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { isDark } from '../theme';
import {
  buildRenderDocument,
  cachePanelHeight,
  getCachedPanelHeight,
  RENDER_PANEL_CHANNEL,
} from '../renderPanel';
import { showToast } from '../composables/useFeedback';
import type { TavernRuntimeHub } from '../composables/useTavernRuntimeHub';

const props = withDefaults(
  defineProps<{
    transparent?: boolean;
    runtimeHub?: TavernRuntimeHub;
  }>(),
  { transparent: false, runtimeHub: undefined },
);

const emit = defineEmits<{
  (e: 'fill-input', text: string): void;
  (e: 'send-message', text: string): void;
  (e: 'switch-greeting', index: number): void;
  (e: 'mvu-replace', data: { stat_data?: unknown; display_data?: unknown }): void;
}>();

/** 消息画布根元素(ChatWindow 经 expose 取用:滚动容器、脚本容器与资源卡片扫描的根) */
const el = ref<HTMLElement | null>(null);

interface ActivePanel {
  frame: HTMLIFrameElement;
  nonce: string;
  html: string;
  ready: boolean;
  injected: boolean;
  fallbackTimer: ReturnType<typeof setTimeout> | null;
}

/** 单例消息分发表(按 nonce 索引):避免每个渲染面板各挂一份永不卸载的 window message 监听,
 *  同时兼容 WebView2 opaque sandbox iframe 上 ev.source 与 frame.contentWindow 不全等的场景。 */
const activePanels = new Map<string, ActivePanel>();
const retryTimers = new Set<ReturnType<typeof setTimeout>>();
let resizeTimer: ReturnType<typeof setTimeout> | null = null;
type BuildUnifiedCompatFn = typeof import('../sandbox/th-runtime').buildUnifiedCompatScript;
let buildCompatFn: BuildUnifiedCompatFn | null = null;

async function ensureCompatLoaded(): Promise<BuildUnifiedCompatFn | null> {
  if (buildCompatFn) return buildCompatFn;
  try {
    const mod = await import('../sandbox/th-runtime');
    buildCompatFn = mod.buildUnifiedCompatScript;
    return buildCompatFn;
  } catch {
    return null;
  }
}

function clampPanelHeight(h: number): number {
  return Math.min(Math.max(Math.round(h), 80), 3000);
}

function readCachedHeight(panel: HTMLElement, nonce: string): number {
  return Number(panel.dataset.kdPlaceholderHeight) || getCachedPanelHeight(nonce) || 0;
}

function sendPanelViewportHeight(rec: ActivePanel): void {
  if (!rec.injected || !rec.frame.isConnected) return;
  const win = rec.frame.contentWindow;
  if (!win) return;
  const height = Math.round(typeof window !== 'undefined' ? window.innerHeight || 0 : 0);
  if (height <= 0) return;
  try {
    win.postMessage({ channel: RENDER_PANEL_CHANNEL, nonce: rec.nonce, type: 'viewport', height }, '*');
  } catch {
    /* 跨源帧不可投递时静默忽略 */
  }
}

function broadcastPanelViewportHeight(): void {
  for (const [key, rec] of activePanels) {
    if (!rec.frame.isConnected) {
      if (rec.fallbackTimer !== null) clearTimeout(rec.fallbackTimer);
      activePanels.delete(key);
      continue;
    }
    sendPanelViewportHeight(rec);
  }
}

function onWindowResize(): void {
  if (resizeTimer !== null) clearTimeout(resizeTimer);
  resizeTimer = setTimeout(() => {
    resizeTimer = null;
    broadcastPanelViewportHeight();
  }, 100);
}

function injectPanel(rec: ActivePanel): void {
  if (rec.injected || !rec.frame.isConnected) return;
  const win = rec.frame.contentWindow;
  if (!win) return;
  rec.injected = true;
  if (rec.fallbackTimer !== null) {
    clearTimeout(rec.fallbackTimer);
    rec.fallbackTimer = null;
  }
  const runtimeSnapshot = props.runtimeHub?.buildSnapshot({
    iframeName: `TH-render--${rec.nonce.slice(0, 8)}`,
  });
  let compatScript: string | undefined;
  if (buildCompatFn) {
    try {
      compatScript = buildCompatFn({
        mode: 'render-frame',
        channel: RENDER_PANEL_CHANNEL,
        nonce: rec.nonce,
        snapshot: runtimeSnapshot ?? null,
      });
    } catch {
      compatScript = undefined;
    }
  }
  win.postMessage(
    {
      channel: RENDER_PANEL_CHANNEL,
      nonce: rec.nonce,
      type: 'boot',
      html: rec.html,
      ...(runtimeSnapshot ? { runtimeSnapshot } : {}),
      ...(compatScript ? { compatScript } : {}),
    },
    '*',
  );
  props.runtimeHub?.registerFrame({
    win,
    nonce: rec.nonce,
    channel: RENDER_PANEL_CHANNEL,
    kind: 'render-frame',
    frame: rec.frame,
  });
  sendPanelViewportHeight(rec);
}

function handlePanelMessage(ev: MessageEvent): void {
  const m = ev.data as Record<string, unknown> | null;
  if (!m || m.channel !== RENDER_PANEL_CHANNEL || typeof m.nonce !== 'string') return;
  const rec = activePanels.get(m.nonce);
  if (!rec) return;
  if (!rec.frame.isConnected) {
    if (rec.fallbackTimer !== null) clearTimeout(rec.fallbackTimer);
    props.runtimeHub?.unregisterFrame(RENDER_PANEL_CHANNEL, m.nonce);
    activePanels.delete(m.nonce);
    return;
  }
  if (ev.source && rec.frame.contentWindow && ev.source !== rec.frame.contentWindow) return;
  if (
    props.runtimeHub?.handleFrameMessage(m, {
      channel: RENDER_PANEL_CHANNEL,
      nonce: rec.nonce,
      win: rec.frame.contentWindow,
    })
  ) {
    return;
  }
  if (m.type === 'ready' && !rec.ready) {
    rec.ready = true;
    void injectPanel(rec);
  } else if (m.type === 'mvu-replace' && m.data && typeof m.data === 'object') {
    emit('mvu-replace', m.data as { stat_data?: unknown; display_data?: unknown });
  } else if (m.type === 'kd-panel-resize' && typeof m.height === 'number') {
    const h = clampPanelHeight(m.height);
    if (rec.frame.style.height !== `${h}px`) rec.frame.style.height = `${h}px`;
    cachePanelHeight(rec.nonce, h);
    const panel = rec.frame.closest<HTMLElement>('[data-kd-render-panel="1"]');
    if (panel) {
      panel.dataset.kdPlaceholderHeight = String(h);
      panel.style.removeProperty('min-height');
    }
  } else if (m.type === 'kd-panel-fill' && typeof m.text === 'string') {
    emit('fill-input', m.text);
  } else if (m.type === 'kd-panel-send' && typeof m.text === 'string') {
    emit('send-message', m.text);
  } else if (m.type === 'kd-panel-switch-greeting' && typeof m.index === 'number') {
    emit('switch-greeting', m.index);
  } else if (m.type === 'kd-panel-toast' && typeof m.message === 'string') {
    const level = m.level === 'success' ? 'success' : m.level === 'error' ? 'error' : 'info';
    showToast(m.message.slice(0, 160), level);
  } else if (m.type === 'kd-panel-event') {
    console.info('[kedai-render-panel]', m.message ?? '');
  }
}

// 隔离的 srcdoc 无法可靠继承外层明暗设置。只在切换明暗或复用旧缓存时刷新静态页。
function syncStaticTone(): void {
  if (!el.value) return;
  const tone = isDark.value ? 'dark' : 'light';
  const selector = `iframe[data-kd-static-body="1"][sandbox=""]:not([data-kd-static-tone="${tone}"])`;
  for (const frame of el.value.querySelectorAll<HTMLIFrameElement>(selector)) {
    const source = frame.getAttribute('srcdoc');
    if (!source?.startsWith('<!doctype html><html data-kd-static-tone="')) continue;
    frame.dataset.kdStaticTone = tone;
    frame.srcdoc = source.replace(/data-kd-static-tone="(light|dark|auto)"/, `data-kd-static-tone="${tone}"`);
  }
}
watch(isDark, syncStaticTone, { flush: 'post' });

onMounted(() => {
  syncStaticTone();
  window.addEventListener('message', handlePanelMessage);
  window.addEventListener('resize', onWindowResize);
});

onBeforeUnmount(() => {
  window.removeEventListener('message', handlePanelMessage);
  window.removeEventListener('resize', onWindowResize);
  if (resizeTimer !== null) {
    clearTimeout(resizeTimer);
    resizeTimer = null;
  }
  for (const [key, rec] of activePanels) {
    const curH = Number.parseInt(rec.frame.style.height, 10) || Math.ceil(rec.frame.getBoundingClientRect().height);
    if (curH > 0) cachePanelHeight(key, curH);
    if (rec.fallbackTimer !== null) clearTimeout(rec.fallbackTimer);
    props.runtimeHub?.unregisterFrame(RENDER_PANEL_CHANNEL, key);
  }
  activePanels.clear();
  for (const t of retryTimers) clearTimeout(t);
  retryTimers.clear();
});

/**
 * 渲染面板水合:面板占位 HTML 随消息渲染注入(渲染缓存见 ChatMessageItem),
 * 本函数扫描画布内未投递的面板 iframe 并投递面板 HTML(仿 hydrateRemoteResources
 * 的 ready/boot 双向认证 + 超时兜底;面板 HTML 直接内嵌于 data-kd-render-code,
 * 无后端代理)。重复调用幂等(kdLoaded 闩锁)。
 */
async function hydrate(): Promise<void> {
  if (!el.value) return;
  syncStaticTone();
  for (const [key, rec] of activePanels) {
    if (!rec.frame.isConnected) {
      if (rec.fallbackTimer !== null) clearTimeout(rec.fallbackTimer);
      props.runtimeHub?.unregisterFrame(RENDER_PANEL_CHANNEL, key);
      activePanels.delete(key);
    }
  }
  const panels = el.value.querySelectorAll<HTMLElement>('[data-kd-render-panel="1"][data-kd-render-nonce]');
  if (panels.length > 0 && !buildCompatFn) {
    await ensureCompatLoaded();
  }
  for (const panel of panels) {
    const frame = panel.querySelector<HTMLIFrameElement>('[data-kd-render-frame="1"]');
    if (!frame || frame.dataset.kdLoaded) continue;
    const nonce = panel.dataset.kdRenderNonce;
    const code = panel.dataset.kdRenderCode;
    if (!nonce || code === undefined) continue;
    const cachedH = readCachedHeight(panel, nonce);
    if (cachedH > 0) {
      panel.dataset.kdPlaceholderHeight = String(cachedH);
      if (!frame.style.height) frame.style.height = `${cachedH}px`;
    }
    const html = buildRenderDocument(code, RENDER_PANEL_CHANNEL, nonce);
    const win = frame.contentWindow;
    if (!win) {
      const retry = (attempt: number): void => {
        if (frame.dataset.kdLoaded || !frame.isConnected) return;
        if (frame.contentWindow) void hydrate();
        else if (attempt < 50) {
          const t = setTimeout(() => {
            retryTimers.delete(t);
            retry(attempt + 1);
          }, 300);
          retryTimers.add(t);
        }
      };
      const t = setTimeout(() => {
        retryTimers.delete(t);
        retry(1);
      }, 300);
      retryTimers.add(t);
      continue;
    }
    frame.dataset.kdLoaded = '1';
    const rec: ActivePanel = {
      frame,
      nonce,
      html,
      ready: false,
      injected: false,
      fallbackTimer: null,
    };
    const prev = activePanels.get(nonce);
    if (prev?.fallbackTimer !== null && prev?.fallbackTimer !== undefined) {
      clearTimeout(prev.fallbackTimer);
    }
    activePanels.set(nonce, rec);
    rec.fallbackTimer = setTimeout(() => {
      rec.fallbackTimer = null;
      if (!rec.ready) void injectPanel(rec);
    }, 12000);
  }
}

/** 渲染面板折叠切换 + 角色卡正文行动选项委托点击(.ag-opt / .ag-opt-edit) */
function onToggle(e: MouseEvent): void {
  const target = e.target as HTMLElement | null;
  if (!target || typeof target.closest !== 'function') return;

  // 行动抉择卡：点 [✎] 回填输入框自由编辑；点选项行直接发送推进
  const editBtn = target.closest<HTMLElement>('.ag-opt-edit, .custom-ag-opt-edit');
  if (editBtn) {
    const optBox = editBtn.closest<HTMLElement>('.ag-opt, .custom-ag-opt');
    const raw = optBox?.querySelector<HTMLElement>('.ag-opt-txt, .custom-ag-opt-txt')?.textContent ?? '';
    const clean = raw.replace(/^\s*\d+[.、\s]*/, '').replace(/\|/g, '｜').trim();
    if (clean) {
      e.preventDefault();
      e.stopPropagation();
      emit('fill-input', clean);
      showToast('已填入输入框，可自由编辑后发送', 'info');
    }
    return;
  }
  const optRow = target.closest<HTMLElement>('.ag-opt, .custom-ag-opt');
  if (optRow) {
    const raw = optRow.querySelector<HTMLElement>('.ag-opt-txt, .custom-ag-opt-txt')?.textContent ?? '';
    const clean = raw.replace(/^\s*\d+[.、\s]*/, '').replace(/\|/g, '｜').trim();
    if (clean) {
      e.preventDefault();
      e.stopPropagation();
      optRow.classList.add('ag-sending');
      emit('send-message', clean);
      setTimeout(() => optRow.classList.remove('ag-sending'), 2000);
    }
    return;
  }

  const btn = target.closest<HTMLElement>('.sv-render-panel-toggle');
  if (!btn) return;
  const panel = btn.closest<HTMLElement>('[data-kd-render-panel="1"]');
  const code = panel?.dataset.kdRenderCode;
  if (!panel || code === undefined) return;
  const frame = panel.querySelector<HTMLElement>('[data-kd-render-frame="1"], [data-kd-static-body]');
  const note = panel.querySelector<HTMLElement>('.sv-render-panel-note');
  const nonce = panel.dataset.kdRenderNonce ?? '';
  if (panel.dataset.kdFolded === '1') {
    panel.dataset.kdFolded = '';
    const cachedH = nonce ? readCachedHeight(panel, nonce) : 0;
    if (cachedH > 0) {
      panel.dataset.kdPlaceholderHeight = String(cachedH);
      panel.style.minHeight = `${cachedH}px`;
      if (frame) frame.style.height = `${cachedH}px`;
    }
    if (frame) frame.style.display = '';
    if (note) note.style.display = '';
    panel.querySelector<HTMLElement>('[data-kd-render-code-text]')?.remove();
    btn.textContent = '收起 ▾';
    btn.title = '查看源码';
    btn.setAttribute('aria-expanded', 'true');
    void hydrate();
  } else {
    const measuredH =
      (frame ? Number.parseInt(frame.style.height, 10) || Math.ceil(frame.getBoundingClientRect().height) : 0) ||
      readCachedHeight(panel, nonce);
    if (nonce && measuredH > 0) {
      const clamped = clampPanelHeight(measuredH);
      panel.dataset.kdPlaceholderHeight = String(clamped);
      cachePanelHeight(nonce, clamped);
    }
    panel.dataset.kdFolded = '1';
    panel.style.removeProperty('min-height');
    if (frame) frame.style.display = 'none';
    if (note) note.style.display = 'none';
    const codeEl = document.createElement('pre');
    codeEl.dataset.kdRenderCodeText = '1';
    codeEl.textContent = code;
    panel.appendChild(codeEl);
    btn.textContent = '展开 ▸';
    btn.title = '展开预览';
    btn.setAttribute('aria-expanded', 'false');
  }
}

defineExpose({ el, hydrate });
</script>

<template>
  <!-- 消息画布(原 ChatWindow 的 scrollArea 容器;DOM 类名与结构语义不变) -->
  <div
    ref="el"
    class="sv-canvas"
    :class="{ 'sv-canvas--ambient': transparent }"
    @click="onToggle"
  >
    <slot />
  </div>
</template>

<style scoped>
/* 环境层可见时只让出底色;顶层段带仍由全局 .sv-canvas 的 background-image 提供。 */
.sv-canvas--ambient {
  background-color: transparent;
}
</style>
