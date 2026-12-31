<script setup lang="ts">
// 阅读器直接挂载业务分区。窗口关闭和分区返回分别检查未保存的修改。
import { computed, nextTick, onBeforeUnmount, onMounted, provide, ref, watch } from 'vue';
import { useAppStore } from '../../store';
import type { SettingsSectionKey } from '../../onboarding';
import { CONNECTION_EXIT, type ConnectionExit } from '../../composables/connectionExit';
import { useDialogFocus } from '../../composables/useDialogFocus';
import { INLINE_PANEL_FLAG } from '../settings/inlinePanels';
import { isDataTab, isModelTab, resolveSectionKey, sectionItems } from '../settings/settingsRoutes';
import SettingsModal from '../SettingsModal.vue';
import type { MenuAction } from './menu';
import Icon from './Icon.vue';

const props = defineProps<{ items: Record<string, MenuAction>; preview?: boolean; nested?: boolean }>();
const emit = defineEmits<{ index: []; preset: []; dismiss: [all: boolean] }>();
const store = useAppStore();
const root = ref<HTMLElement | null>(null);
const content = ref<HTMLElement>();
const section = ref<SettingsSectionKey>();
const item = computed(() => section.value && props.items[sectionItems[section.value]]);
const trail: { key: SettingsSectionKey; scroll: number; focus: HTMLElement | null }[] = [];

const turn = ref(props.nested ? 'step-next' : '');
function close(all = false) {
  emit('dismiss', all);
  store.requestSettingsClose();
}
const resetConnections = ref(0);
let leaveConnections: ConnectionExit | undefined;
provide(CONNECTION_EXIT, guard => {
  leaveConnections = guard;
  return () => { if (leaveConnections === guard) leaveConnections = undefined; };
});
async function back() {
  const previous = trail.at(-1);
  if (!previous) return close();
  if (section.value && isModelTab(section.value) && leaveConnections) {
    const from = section.value;
    const guard = leaveConnections;
    const decision = await guard();
    if (decision === 'stay' || !store.settingsOpen || section.value !== from
        || guard !== leaveConnections || trail.at(-1) !== previous) return;
    if (decision === 'discard') resetConnections.value++;
  }
  trail.pop();
  turn.value = 'step-prev';
  section.value = previous.key;
  void nextTick(() => {
    if (content.value) content.value.scrollTop = previous.scroll;
    (previous.focus?.isConnected ? previous.focus : root.value)?.focus({ preventScroll: true });
  });
}
useDialogFocus(root, back);

function panel(action: string) {
  if (!Object.hasOwn(INLINE_PANEL_FLAG, action)) return;
  const flag = INLINE_PANEL_FLAG[action];
  if (!flag) return;
  if (action === 'importBundle') {
    store.openPanelFromSettings(flag, 'reader', 'transfer', true);
    return;
  }
  store.openPanelFromSettings(flag, 'reader', section.value ?? 'connections', !!section.value);
}
function show(request: SettingsSectionKey) {
  const key = resolveSectionKey(request);
  // 旧版教程及深链使用 prompt。始终转到阅读器的同一份预设选择器。
  if (key === 'prompt') {
    if (store.requestSettingsClose()) emit('preset');
    return;
  }
  if (!key || !Object.hasOwn(props.items, sectionItems[key])) return;
  if (key === section.value) return;
  // 同一编辑区的页签切换不增加返回层级。
  if (section.value && ((isDataTab(section.value) && isDataTab(key)) || (isModelTab(section.value) && isModelTab(key)))) {
    turn.value = '';
    section.value = key;
    if (content.value) content.value.scrollTop = 0;
    return;
  }
  // 同一条跳转链只保留一份来源，防止在教程和目标分区间来回堆叠。
  const index = trail.findIndex(entry => entry.key === key || (isModelTab(key) && isModelTab(entry.key)));
  if (index >= 0) {
    trail.length = index + 1;
    back();
    return;
  }
  if (section.value) turn.value = 'step-next';
  if (section.value) trail.push({
    key: section.value, scroll: content.value?.scrollTop ?? 0,
    focus: document.activeElement as HTMLElement | null,
  });
  section.value = key;
  void nextTick(() => {
    if (content.value) content.value.scrollTop = 0;
    root.value?.querySelector('button')?.focus({ preventScroll: true });
  });
}
// 先记录入口再将分区设为 inert，否则异步挂载的编辑器只能看到 body。
let panelTrigger: HTMLElement | null = null;
watch(() => store.readerSettingsSuspended, async suspended => {
  if (suspended) {
    panelTrigger = document.activeElement as HTMLElement | null;
    return;
  }
  await nextTick();
  if (panelTrigger && root.value?.contains(panelTrigger)) panelTrigger.focus({ preventScroll: true });
  panelTrigger = null;
});

// 编辑器关闭后继续使用原实例。只有目标确实变了才切换正文。
watch(() => store.settingsRestore, target => {
  if (target?.domain !== 'reader') return;
  store.consumeSettingsRestore();
  show(target.section);
});
watch(() => store.settingsNav, nav => {
  if (!nav) return;
  store.clearSettingsNav();
  if (nav.request.kind === 'panel') panel(nav.request.panel);
  else show(nav.request.section);
}, { immediate: true });
if (!section.value && store.settingsOpen) {
  const restored = store.consumeSettingsRestore();
  if (restored) show(restored.section);
  if (!section.value) {
    close();
    emit('index');
  }
}
function navigate(event: Event) {
  const detail = (event as CustomEvent<{ section?: SettingsSectionKey; action?: string; close?: boolean }>).detail;
  if (detail?.close) close();
  else if (detail?.action) panel(detail.action);
  else if (detail?.section) show(detail.section);
}
function systemBack(event: Event) {
  if (event.defaultPrevented || !root.value?.contains(document.activeElement)) return;
  event.preventDefault();
  back();
}
onMounted(() => {
  window.addEventListener('kedai:settings-navigate', navigate);
  window.addEventListener('kedai:back', systemBack);
});
onBeforeUnmount(() => {
  window.removeEventListener('kedai:settings-navigate', navigate);
  window.removeEventListener('kedai:back', systemBack);
});
</script>

<template>
  <div
    v-if="section && item" class="sv-modal-mask readerSectionMask" :class="[{ readerPreview: preview, readerNested: nested }, turn]"
    :inert="store.readerSettingsSuspended" @click.self="close(true)">
    <section ref="root" role="dialog" aria-modal="true" :aria-label="item.label" class="readerSection" :class="{ readerData: isDataTab(section) }" :data-section="section" tabindex="-1">
      <div class="sectionHead reader-window-head">
        <button type="button" aria-label="上一级" @click="back"><Icon name="arrow-left" /></button>
        <h2><Icon :name="item.icon" />{{ item.label }}</h2>
        <button type="button" aria-label="关闭" @click="close(true)"><Icon name="x" /></button>
      </div>
      <div class="tourDock" data-tour-dock></div>
      <div v-if="isModelTab(section)" class="sectionScope modelTabs" role="group" aria-label="模型与回复">
        <button type="button" data-model-tab="connections" :aria-pressed="section === 'connections'" @click="show('connections')">模型连接</button>
        <button type="button" data-model-tab="api" :aria-pressed="section === 'api'" @click="show('api')">回复设置</button>
      </div>
      <div ref="content" class="sectionBody" @animationend.self="turn = ''">
        <p v-if="store.settingsError" class="sv-feedback err" role="alert">{{ store.settingsError }}</p>
        <SettingsModal :active-section="section" :reset-connections="resetConnections" reader />
      </div>
    </section>
  </div>
</template>

<style src="./section.css"></style>
