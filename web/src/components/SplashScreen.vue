<script setup lang="ts">
// 电脑沿用 HTML 静态占位直到主界面可操作。手机由对应的启动层接管。
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useAppStore } from '../store';
import { whenThemeReady } from '../theme/registry';
import { notifyNativeFirstFrame, whenFirstScreenReady } from '../bootReady';

import { openingSkin } from './reader/opening';
import { readerDocument, startOpening } from './reader/startOpening';

const props = defineProps<{
  desktop?: boolean;
  waitingForReader?: boolean;
  themed?: boolean;
  reader?: boolean;
}>();
const emit = defineEmits<{ finished: [] }>();
const surface = ref<HTMLElement>();
const animated = !!props.themed;
let stop: (() => void) | null = null;
onBeforeUnmount(() => stop?.());
const store = useAppStore();
const fading = ref(false);

function removePlaceholder() {
  document.getElementById('kd-boot-splash')?.remove();
  document.getElementById('kd-boot-style')?.remove();
}

function releaseContent() {
  store.splashDone = true;
}

onMounted(() => {
  const resources = Promise.all([
    whenThemeReady().catch(() => undefined),
    whenFirstScreenReady().catch(() => undefined),
  ]);
  if (props.desktop) {
    // 静态占位已按主题上色。首轮 DOM 提交后立即通知桌面壳，
    // 不让隐藏窗口反过来等待自己被显示后才会触发的动画帧。
    let cancelled = false;
    void nextTick(() => {
      if (!cancelled) notifyNativeFirstFrame();
    });
    const reader = new Promise<void>((resolve) => {
      if (!props.waitingForReader) resolve();
      else watch(() => props.waitingForReader, () => resolve(), { once: true, flush: 'post' });
    });
    const reveal = () => {
      if (cancelled) return;
      cancelled = true;
      clearTimeout(deadline);
      removePlaceholder();
      releaseContent();
    };
    const deadline = setTimeout(reveal, 2200);
    stop = () => {
      cancelled = true;
      clearTimeout(deadline);
    };
    void Promise.all([resources, reader]).then(reveal);
    return;
  }

  removePlaceholder();

  // 下一帧确认合成层已上屏后通知原生壳（桌面展示窗口 / Android 释放 SplashScreen）
  function painted() {
    if (typeof requestAnimationFrame === 'function') requestAnimationFrame(() => notifyNativeFirstFrame());
    else notifyNativeFirstFrame();
  }

  let fadeStarted = false;
  const startFade = (): void => {
    if (fadeStarted) return;
    fadeStarted = true;
    fading.value = true;
    setTimeout(() => {
      releaseContent();
      if (props.themed) emit('finished');
    }, 260);
  };

  // 主题与数据并行。420ms 仅用于传统开屏，四控件版从资源就绪起衔接真实页面。
  const minDisplay = props.reader || animated ? Promise.resolve() : new Promise<void>((resolve) => setTimeout(resolve, 420));
  const ready = Promise.race([
    resources,
    new Promise<void>((resolve) => setTimeout(resolve, 2200)),
  ]);
  if (animated && surface.value) {
    const root = document.documentElement.dataset;
    const skin = openingSkin(root.palette ?? '');
    stop = startOpening(surface.value, skin, root.theme === 'dark', ready,
      releaseContent, () => emit('finished'), painted);
    return;
  }
  if (props.reader) {
    // 减弱动效或宽屏时，系统启动窗直接交给阅读页，不走传统开屏。
    let cancelled = false;
    let frame = 0;
    stop = () => { cancelled = true; cancelAnimationFrame(frame); };
    void ready.then(() => {
      if (cancelled) return;
      releaseContent();
      const deadline = performance.now() + 320;
      const reveal = () => {
        if (cancelled) return;
        if (!readerDocument() && performance.now() < deadline) {
          frame = requestAnimationFrame(reveal);
          return;
        }
        notifyNativeFirstFrame();
        emit('finished');
      };
      frame = requestAnimationFrame(reveal);
    });
    return;
  }
  painted();
  void Promise.all([minDisplay,ready]).then(startFade);
});

const letters = 'MORITAVERN'.split('');
</script>

<template>
  <div v-if="animated" ref="surface" aria-hidden="true" class="reader-opening" />
  <div v-else-if="!reader && !desktop" class="sv-splash" :class="{ 'fade-out': fading }">
    <div class="sv-splash-content">
      <img class="sv-splash-logo" src="/logo.png" alt="MoriTavern" draggable="false" />
      <h1 class="sv-splash-title">
        <span
          v-for="(letter, i) in letters"
          :key="i"
          :style="{ '--i': i }"
        >{{ letter }}</span>
      </h1>
    </div>
  </div>
</template>

<style scoped>
.reader-opening {
  position: fixed;
  inset: 0;
  z-index: var(--z-splash);
  overflow: hidden;
  isolation: isolate;
  width: 100%;
  height: 100%;
  pointer-events: none;
}
/* UIP-14 契约保留:逐字序号经 --i 传入 + 令牌求值，同时收紧首屏节奏消除卡顿感 */
.sv-splash-logo {
  border-radius: 18px;
}
.sv-splash-title {
  font-size: clamp(20px, 5.5vw, 28px);
  letter-spacing: 0.2em;
}
.sv-splash-title span {
  animation-delay: calc(var(--dur-slower) + var(--stagger-step) * 2 * var(--i, 0));
  animation-duration: var(--dur-normal);
  animation-fill-mode: both;
}
</style>
