<script setup lang="ts">
// 超出前端渲染深度的旧楼层折叠提示条：点击即可仅展开本楼重界面，不影响其余旧楼。
defineProps<{
  depth: number;
}>();
const emit = defineEmits<{
  reveal: [];
}>();
</script>

<template>
  <div class="kd-depth-bar">
    <span class="kd-depth-note">已按渲染深度（最近 {{ depth }} 楼）暂停本楼重界面以保持流畅</span>
    <button type="button" class="kd-depth-btn" @click="emit('reveal')">展开本楼界面</button>
  </div>
</template>

<style scoped>
.kd-depth-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  margin: calc(var(--space-1) * -1) 0 var(--space-3) var(--space-10);
  padding: var(--space-1-5) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) dashed var(--sv-line-strong);
  background: var(--sv-surface);
  font-size: var(--text-xs);
  color: var(--sv-ink-faint);
}
.kd-depth-note {
  min-width: 0;
  flex: 1;
}
.kd-depth-btn {
  flex-shrink: 0;
  padding: var(--space-1) var(--space-2);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
  color: var(--sv-ink);
  font-size: var(--text-xs);
  font-weight: 600;
  cursor: pointer;
}
.kd-depth-btn:hover {
  border-color: var(--sv-pink-deep);
  color: var(--sv-pink-deep);
}
@media (max-width: 767px) {
  .kd-depth-bar {
    margin-left: 0;
  }
  .kd-depth-btn {
    min-height: 36px;
    padding: var(--space-1-5) var(--space-2-5);
  }
}
</style>
