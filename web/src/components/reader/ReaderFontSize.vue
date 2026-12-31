<script setup lang="ts">
import { computed } from 'vue';
import { useAppStore } from '../../store';
import { CHAT_FONT_SIZE_DEFAULT, CHAT_FONT_SIZE_MIN, CHAT_FONT_SIZE_MAX } from '../../stores/uiPrefs';
import ReaderTabs from './ReaderTabs.vue';

const store = useAppStore();
const presets = [['小', 14], ['标准', 16], ['大', 18], ['特大', 20]] as const;
const size = computed({
  get: () => store.chatFontSize ?? CHAT_FONT_SIZE_DEFAULT,
  set: (value: number) => store.setChatFontSize(value),
});
</script>

<template>
  <section class="readerFont" aria-label="正文字号">
    <div class="fontHead">
      <b>正文字号</b>
      <output>{{ store.chatFontSize === null ? '默认' : size + 'px' }}</output>
      <button class="linky" aria-label="恢复默认正文字号" :disabled="store.chatFontSize === null" @click="store.setChatFontSize(null)">恢复默认</button>
    </div>
    <ReaderTabs :active="store.chatFontSize">
      <button
        v-for="[name, value] in presets" :key="value"
        :class="{ on:store.chatFontSize === value }" :aria-pressed="store.chatFontSize === value"
        :aria-label="name + ' ' + value + 'px'" @click="size = value"
      >{{ name }}</button>
    </ReaderTabs>
    <div class="fontSteps">
      <button :disabled="size <= CHAT_FONT_SIZE_MIN" aria-label="减小字号" @click="size--">A−</button>
      <input v-model.number="size" aria-label="正文字号" type="range" :min="CHAT_FONT_SIZE_MIN" :max="CHAT_FONT_SIZE_MAX" />
      <button :disabled="size >= CHAT_FONT_SIZE_MAX" aria-label="增大字号" @click="size++">A+</button>
    </div>
    <div class="fontPreview">
      <small>正文预览</small>
      <p>「今晚的壁炉烧得很暖。」她合上手中的旧日记，抬眼看向你。</p>
    </div>
  </section>
</template>
