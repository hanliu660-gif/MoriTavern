<script setup lang="ts">
import { useAppStore } from '../../store';
import { MODES, REASONING_OPTIONS } from '../chat/useChatInputController';

const store = useAppStore();
</script>

<template>
  <div class="reply-mode">
    <section>
      <h3>生成模式</h3>
      <div class="modePicker" role="group" aria-label="生成模式">
        <button
          v-for="m in MODES" :key="m.key" :data-mode="m.key" :title="m.title"
          :class="{ on: store.agentMode === m.key }" :aria-pressed="store.agentMode === m.key"
          :disabled="store.generating" @click="store.setAgentMode(m.key)">{{ m.label }}</button>
      </div>
      <p class="tip">{{ MODES.find(m => m.key === store.agentMode)?.shortDesc }}</p>
    </section>
    <section>
      <h3>思考强度</h3>
      <div class="modePicker" role="group" aria-label="思考强度">
        <button
          v-for="opt in REASONING_OPTIONS" :key="opt.key" :data-effort="opt.key"
          :class="{ on: store.reasoningEffort === opt.key }" :aria-pressed="store.reasoningEffort === opt.key"
          @click="store.setReasoningEffort(opt.key)">{{ opt.label }}</button>
      </div>
      <p class="tip">只对支持推理的模型生效。强度越高，等待时间和消耗可能越多。</p>
    </section>
  </div>
</template>
<style scoped>
.reply-mode { display:grid; grid-template-columns:repeat(auto-fit,minmax(min(100%,320px),1fr)); gap:16px 28px; margin:0 0 20px; padding-bottom:18px; border-bottom:1px solid var(--sv-line) }
h3 { font-size:15px; margin:0 0 10px }
.modePicker { display:flex; flex-wrap:wrap; gap:6px }
.modePicker button { flex:1 1 auto; font:inherit; font-size:14px; padding:7px 8px; border:1px solid var(--sv-line); background:transparent; color:var(--sv-ink); min-height:38px; border-radius:12px; cursor:pointer }
.modePicker button.on { color:var(--sv-pink-deep); background:var(--sv-pink-light); border-color:transparent; font-weight:650 }
.modePicker button:disabled { opacity:.6; cursor:default }
.tip { font-size:13px; color:var(--sv-ink-dim); line-height:1.6; margin:9px 0 0 }
</style>
