<script setup lang="ts">
// 启动动画（双端统一首屏规范）：
// 1) 挂载即移除 index.html 零毫秒静态开屏壳，原地无缝接管，并通知原生壳首帧已就绪；
// 2) 等待「最短柔和时长(420ms) + 主题 CSS + 首屏主区就绪(上限 2.2s)」后 GPU 合成层平滑淡出；
//    既不死等 1.6 秒卡节奏，也不在数据未落盘前抢先揭幕导致闪跳。
import { onMounted, ref } from 'vue';
import { useAppStore } from '../store';
import { whenThemeReady } from '../theme/registry';
import { notifyNativeFirstFrame, whenFirstScreenReady } from '../bootReady';

const store = useAppStore();
const fading = ref(false);

onMounted(() => {
  // 原地接管 index.html 静态开屏层，消除双层叠加
  document.getElementById('kd-boot-splash')?.remove();
  document.getElementById('kd-boot-style')?.remove();

  // 下一帧确认合成层已上屏后通知原生壳（桌面展示窗口 / Android 释放 SplashScreen）
  if (typeof requestAnimationFrame === 'function') {
    requestAnimationFrame(() => notifyNativeFirstFrame());
  } else {
    notifyNativeFirstFrame();
  }

  let fadeStarted = false;
  const startFade = (): void => {
    if (fadeStarted) return;
    fadeStarted = true;
    fading.value = true;
    setTimeout(() => {
      store.splashDone = true;
    }, 260);
  };

  // 最短 420ms 柔和过渡（防一闪而过），同时等主题 CSS 与首屏 P0 数据就绪（各自带 2.2s 兜底上限）
  const minDisplay = new Promise<void>((resolve) => setTimeout(resolve, 420));
  const themeCss = Promise.race([
    whenThemeReady().catch(() => undefined),
    new Promise<void>((resolve) => setTimeout(resolve, 2200)),
  ]);
  const firstScreen = Promise.race([
    whenFirstScreenReady().catch(() => undefined),
    new Promise<void>((resolve) => setTimeout(resolve, 2200)),
  ]);
  void Promise.all([minDisplay, themeCss, firstScreen]).then(startFade);
});

const letters = 'MORITAVERN'.split('');
</script>

<template>
  <div class="sv-splash" :class="{ 'fade-out': fading }">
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
