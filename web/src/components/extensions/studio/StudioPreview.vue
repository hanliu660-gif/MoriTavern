<script setup lang="ts">
import { computed } from 'vue';
import type { Studio } from '../../../extensions/studio/usePluginStudio';
import Icon from '../../reader/Icon.vue';
import PluginPreview from '../view/PluginPreview.vue';

const props = defineProps<{ studio: Studio }>();
const s = props.studio;
const events = [
  { id: 'message', label: '模拟新消息' }, { id: 'session', label: '模拟切换会话' },
  { id: 'character', label: '模拟切换角色' },
] as const;
const available = computed(() => events.filter(e => s.preview?.subscriptions.includes(e.id)));
const fields = computed(() => Object.entries(s.preview?.manifest.settings ?? {}));
function setValue(id: string, event: Event) {
  const input = event.target;
  if (input instanceof HTMLSelectElement) s.setPreviewSetting(id, input.value);
  else if (input instanceof HTMLInputElement) {
    if (input.type === 'checkbox') s.setPreviewSetting(id, input.checked);
    else if (input.type === 'number') s.setPreviewSetting(id, input.valueAsNumber);
    else s.setPreviewSetting(id, input.value);
  }
}
</script>

<template>
  <section class="ms-scroll ms-body ms-preview" aria-label="隔离预览">
    <div class="ms-bar ms-between">
      <h3 class="ms-subhead">模拟会话</h3>
      <button type="button" class="ms-btn" :disabled="!!s.busy" @click="s.simulate({ type: 'start' }, true)">
        {{ s.preview ? '重置预览' : '开始模拟' }}
      </button>
    </div>
    <p class="ms-note">这里只使用示例数据。私有存储随预览重置，点击按钮只会模拟操作。</p>
    <div class="ms-bar" role="group" aria-label="模拟设备和外观">
      <button
        type="button" class="ms-btn" :aria-pressed="s.appearance.mobile" :disabled="!!s.busy"
        :aria-label="s.appearance.mobile ? '模拟桌面' : '模拟手机'" @click="s.changeAppearance('mobile', !s.appearance.mobile)">
        <Icon :name="s.appearance.mobile ? 'smartphone' : 'monitor'" :size="16" />
        {{ s.appearance.mobile ? '手机' : '桌面' }}
      </button>
      <button
        type="button" class="ms-btn" :aria-pressed="s.appearance.dark" :disabled="!!s.busy"
        :aria-label="s.appearance.dark ? '模拟日间' : '模拟夜间'" @click="s.changeAppearance('dark', !s.appearance.dark)">
        <Icon :name="s.appearance.dark ? 'moon-star' : 'sun'" :size="16" />
        {{ s.appearance.dark ? '夜间' : '日间' }}
      </button>
      <span v-if="s.preview" class="ms-note">{{ s.preview.elapsedMs }} ms</span>
    </div>
    <p v-if="!s.preview" class="ms-placeholder">运行预览后，可以在这里体验插件，查看操作和调试记录。</p>
    <template v-else>
      <div class="ms-screen" :class="{ 'ms-phone': s.appearance.mobile }" :inert="!!s.busy">
        <PluginPreview :item="s.preview.item" :dark="s.appearance.dark" @action="s.simulate({ type: 'action', id: $event })" />
      </div>
      <div v-if="available.length" class="ms-bar">
        <button
          v-for="event in available" :key="event.id" type="button" class="ms-btn" :disabled="!!s.busy"
          @click="s.simulate({ type: event.id })">{{ event.label }}</button>
      </div>
      <details v-if="fields.length" class="ms-compare">
        <summary>模拟插件设置</summary>
        <form class="ms-form" @submit.prevent="s.simulate({ type: 'settings' })">
          <label v-for="[id, spec] in fields" :key="id">
            <span>{{ spec.label }}</span>
            <input
              v-if="spec.type === 'boolean'" type="checkbox" :checked="!!s.settings[id]" :disabled="!!s.busy"
              @change="setValue(id, $event)">
            <select
              v-else-if="spec.type === 'select'" class="ms-input" :value="s.settings[id]" :disabled="!!s.busy"
              @change="setValue(id, $event)">
              <option v-for="opt in spec.options" :key="opt" :value="opt">{{ opt }}</option>
            </select>
            <input
              v-else-if="spec.type === 'number'" class="ms-input" type="number" :min="spec.min" :max="spec.max"
              step="any" :value="s.settings[id]" required :disabled="!!s.busy" @input="setValue(id, $event)">
            <input v-else class="ms-input" type="text" :value="s.settings[id]" :disabled="!!s.busy" @input="setValue(id, $event)">
          </label>
          <button type="submit" class="ms-btn" :disabled="!!s.busy">应用到预览</button>
        </form>
      </details>
      <details v-if="s.preview.actions.length" class="ms-compare" open>
        <summary>模拟操作 · 未执行</summary>
        <pre v-for="(action, i) in s.preview.actions" :key="i" class="ms-snip">{{ JSON.stringify(action, null, 2) }}</pre>
      </details>
      <details class="ms-compare" :open="!!s.preview.logs.length">
        <summary>调试记录 · {{ s.preview.logs.length }}</summary>
        <p v-if="!s.preview.logs.length" class="ms-note">这次运行没有调试输出。</p>
        <p v-for="(log, i) in s.preview.logs" :key="i" class="ms-message" :class="{ 'ms-risk': log.level !== 'info' }">
          {{ log.level }} · {{ log.text }}
        </p>
      </details>
      <details v-if="s.preview.manifest.permissions.includes('storage')" class="ms-compare">
        <summary>模拟私有存储</summary>
        <pre class="ms-snip">{{ JSON.stringify(s.preview.storage, null, 2) }}</pre>
      </details>
    </template>
  </section>
</template>
