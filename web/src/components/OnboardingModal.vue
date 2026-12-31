<script setup lang="ts">
import { computed, onMounted, ref, shallowRef, watch } from 'vue';
import { useAppStore } from '../store';
import { isAndroid, restartApp } from '../platform';
import LegacyLibraryImport from './settings/LegacyLibraryImport.vue';
import * as api from '../api';
import DataLocationChooser from './DataLocationChooser.vue';
import Icon from './scene/SceneIcon.vue';
import { LocalImportError } from '../utils/transferFiles';
import { STEP_COPY } from '../utils/tutorialCopy';
import { requestTopDialogClose, useDialogFocus } from '../composables/useDialogFocus';
import { PALETTES } from '../theme/palettes';
import { isDark, paletteId, selectPalette, setThemeMode } from '../theme';
import {
  OPTIONAL_TUTORIAL,
  PANEL_STORE_FLAG,
  buildTutorialPlan,
  writeOnboarding,
  type SettingsNavRequest,
  type TutorialPanelKey,
  type TutorialStepId,
} from '../onboarding';

const store = useAppStore();

type Screen = 'welcome' | 'storage' | TutorialStepId;

const storageStatus = ref<api.DataLocationStatus | null>(null);
const storageChosen = ref(true);
const storageBusy = ref(false);
const storageError = ref('');
const restarting = ref(false);

const quickPalettes = PALETTES.filter(p => p.artwork);
const cover = computed(() => quickPalettes.find(p => p.id === paletteId.value)?.artwork ?? 'dusk');
const shortName = { dusk: '暮海', glass: '深海', wood: '木屋', sage: '鼠尾草' };

let storageCheck: Promise<void> | undefined;

async function loadStorageStatus(): Promise<void> {
  try {
    const status = await api.getDataLocation();
    storageStatus.value = status;
    storageChosen.value = !(status.pending && status.managed && status.platform !== 'android' && status.drives.length > 0);
  } catch (e) {
    storageError.value = `读取数据位置失败：${(e as Error).message}`;
  }
}

onMounted(() => { storageCheck = loadStorageStatus(); });

async function confirmStorage(target: string): Promise<void> {
  if (storageBusy.value || restarting.value || !storageStatus.value?.drives.some((d) => d.letter === target)) return;
  storageBusy.value = true;
  storageError.value = '';
  try {
    await api.selectDataLocation(target);
    restarting.value = true;
    if (!await restartApp()) {
      restarting.value = false;
      storageError.value = '已保存数据位置。请关闭并重新启动 MoriTavern，之后可继续教程。';
    }
  } catch (e) {
    restarting.value = false;
    storageError.value = (e as Error).message;
  } finally {
    storageBusy.value = false;
  }
}

const minimized = ref(false);
const openedSettingsByTour = ref(false);
const openedPanelsByTour = ref<TutorialPanelKey[]>([]);
const shortcuts = ref(false);
const cardPicker = ref<HTMLInputElement | null>(null);
const cardBusy = ref(false);
const cardError = ref('');
const cardResult = ref('');
const blocked = computed(() => storageBusy.value || restarting.value || cardBusy.value);
const plan = buildTutorialPlan();
const current = ref<Screen>('welcome');
const body = ref<HTMLElement | null>(null);
const stepCopy = computed(() => {
  const id = current.value;
  return id === 'welcome' || id === 'storage' ? null : STEP_COPY[id];
});
const position = computed(() => plan.findIndex(id => id === current.value));
const progress = computed(() => position.value < 0 ? '' : `第 ${position.value + 1} / ${plan.length} 步`);
const barInfo = computed(() => {
  const label = stepCopy.value?.navLabel?.split(' · ').at(-1);
  return label ? [progress.value, label].filter(Boolean).join(' · ') : '';
});
const guideOpen = ref(false);

watch([shortcuts, guideOpen], ([quick, guide]) => {
  if ((quick || guide) && body.value) body.value.scrollTop = body.value.scrollHeight;
}, { flush: 'post' });

watch(current, id => {
  if (id === 'r-card') guideOpen.value = false;
  const backToGuide = id === 's-api' && guideOpen.value;
  if (body.value) body.value.scrollTop = backToGuide ? body.value.scrollHeight : 0;
  body.value?.querySelector<HTMLElement>(backToGuide ? '.ob-guide' : '.ob-title')?.focus({ preventScroll: true });
}, { flush: 'post' });

async function startTutorial(): Promise<void> {
  await storageCheck;
  current.value = storageChosen.value ? plan[0] : 'storage';
}

function toggleQuickDark(): void {
  setThemeMode(isDark.value ? 'light' : 'dark');
}

async function importCard(event: Event): Promise<void> {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = '';
  if (!file || blocked.value || store.generating || current.value !== 'r-card') return;
  cardBusy.value = true;
  cardResult.value = cardError.value = '';
  try {
    const record = await store.uploadCharacter(file);
    cardResult.value = store.currentCharacterId === record.id
      ? '已导入并选中角色，可以继续下一步。'
      : '角色卡已导入，可在角色库中选择。';
  } catch (error) {
    cardError.value = error instanceof LocalImportError
      ? error.message : '导入未完成，请检查角色卡后重试。';
  } finally {
    cardBusy.value = false;
  }
}

function goSettings(nav: SettingsNavRequest): void {
  openedSettingsByTour.value = true;
  minimized.value = true;
  if (nav.kind === 'panel') {
    if (!openedPanelsByTour.value.includes(nav.panel)) openedPanelsByTour.value.push(nav.panel);
    store.openSettingsPanel(nav.panel);
  } else {
    if (nav.section === 'sync') store.openSettingsAt('sync', 'lan');
    else store.openSettingsAt(nav.section);
  }
}

function finishAndOpenSection(section: 'connections' | 'sync' | 'extensions'): void {
  openedSettingsByTour.value = false;
  finish();
  if (section === 'sync') store.openSettingsAt('sync', 'lan');
  else store.openSettingsAt(section);
}

function finishAndOpenPanel(panel: TutorialPanelKey): void {
  openedSettingsByTour.value = false;
  finish();
  store.openSettingsPanel(panel);
}

const dock = shallowRef<HTMLElement | null>(null);
const dockBusy = ref(false);
const behindDialog = ref(false);
let returning = false;

watch(minimized, (small, _, cleanup) => {
  if (!small || typeof document === 'undefined') return;
  const nav = stepCopy.value?.nav;
  if (!nav) return;
  const selector = nav.kind === 'section'
    ? `.readerSection[data-section="${nav.section}"] [data-tour-dock]`
    : nav.panel === 'importBundle' ? '.transfer [data-tour-dock]' : '.memory-modal [data-tour-dock]';
  function refresh() {
    // 同时存在旧窗口和新窗口时只跟随本次目标。嵌套面板或反馈打开期间不把浮条挪到它上面。
    const targets = Array.from(document.querySelectorAll<HTMLElement>(selector));
    const active = targets.filter(el => !el.closest('[inert], [hidden], [aria-hidden="true"], .v-leave-active')).at(-1);
    if (returning && !targets.length) {
      minimized.value = false;
      return;
    }
    dock.value = active ?? null;
    dockBusy.value = active?.dataset.tourBusy === 'true';
    behindDialog.value = !active && !!document.querySelector('.sv-modal-mask:not(.ob-mask), [data-dialog-sheet]');
  }
  const observer = new MutationObserver(refresh);
  observer.observe(document.body, {
    childList: true, subtree: true, attributes: true,
    attributeFilter: ['inert', 'hidden', 'aria-hidden', 'data-section', 'data-tour-busy'],
  });
  refresh();
  cleanup(() => {
    observer.disconnect();
    dock.value = null;
    dockBusy.value = behindDialog.value = returning = false;
  });
}, { flush: 'post' });

function resume(): void {
  if (dockBusy.value) return;
  if (dock.value) {
    // 通过当前面板自身的返回流程处理未保存的设置或记忆。
    returning = true;
    if (requestTopDialogClose()) return;
  }
  minimized.value = false;
}

function finish(): void {
  if (blocked.value) return;
  writeOnboarding(localStorage);
  // 跳过教程只退出引导，不能中断后台正在进行的导入或丢弃面板上的修改。
  if (!dock.value && !behindDialog.value) {
    if (openedSettingsByTour.value) store.requestSettingsClose();
    for (const panel of openedPanelsByTour.value) store[PANEL_STORE_FLAG[panel]] = false;
  }
  store.onboardingOpen = false;
}

const modalMask = ref<HTMLElement | null>(null);
useDialogFocus(modalMask, () => {
  if (minimized.value || blocked.value) return;
  if (stepCopy.value && position.value < 0) current.value = 's-api';
  else if (current.value === 's-api' && guideOpen.value) guideOpen.value = false;
  else if (current.value === 'welcome' && shortcuts.value) shortcuts.value = false;
  else finish();
});
</script>

<template>
  <div v-if="minimized && barInfo" class="ob-portal">
    <Teleport :to="dock ?? 'body'" :disabled="!dock">
      <div v-show="!behindDialog" class="ob-bar" :class="{ docked: dock }" role="status">
        <span class="ob-bar-text">{{ barInfo }}</span>
        <button type="button" class="ob-button ob-solid" :disabled="dockBusy" @click="resume">继续教程</button>
        <button type="button" class="ob-close" title="跳过教程" aria-label="跳过教程" @click="finish">
          <svg width="18" height="18" viewBox="0 0 20 20" aria-hidden="true"><path d="m5 5 10 10M15 5 5 15" /></svg>
        </button>
      </div>
    </Teleport>
  </div>

  <div v-else ref="modalMask" class="sv-modal-mask ob-mask">
    <div
      class="sv-modal ob-modal"
      role="dialog"
      aria-modal="true"
      aria-label="新手教程"
      :data-cover="cover"
      :class="{ welcome: current === 'welcome' }"
    >
      <div class="ob-picture" aria-hidden="true" />
      <button
        type="button" class="ob-close" title="跳过教程" aria-label="跳过教程"
        :disabled="blocked" @click="finish"
      >
        <svg width="20" height="20" viewBox="0 0 20 20" aria-hidden="true"><path d="m5 5 10 10M15 5 5 15" /></svg>
      </button>

      <div ref="body" class="ob-body">
        <template v-if="current === 'welcome'">
          <div class="ob-hero">
            <h2 class="ob-title" tabindex="-1">欢迎来到森屿酒馆</h2>
            <p class="ob-lead">选好角色，连接模型，开始你的故事。</p>
          </div>
          <div class="ob-palettes" role="group" aria-label="主题配色与明暗预览">
            <div class="ob-theme-head">
              <span>选择主题</span>
              <button
                type="button" class="ob-link ob-dark-chip" :aria-pressed="isDark"
                aria-label="夜间模式" @click="toggleQuickDark"
              >
                <Icon :name="isDark ? 'sun' : 'moon'" :size="16" />{{ isDark ? '切换浅色' : '切换深色' }}
              </button>
            </div>
            <div class="ob-swatches">
              <button
                v-for="p in quickPalettes" :key="p.id"
                type="button" class="ob-pal-chip" :data-cover="p.artwork"
                :aria-label="p.name" :title="p.name" :aria-pressed="paletteId === p.id"
                @click="selectPalette(p.id)"
              >
                <span class="ob-sample">
                  <svg v-if="paletteId === p.id" viewBox="0 0 16 16" aria-hidden="true">
                    <path d="m3.5 8 3 3 6-6" />
                  </svg>
                </span>
                {{ p.artwork && shortName[p.artwork] }}
              </button>
            </div>
          </div>
          <div class="ob-shortcuts">
            <button
              type="button" class="ob-link ob-reveal" :aria-expanded="shortcuts"
              :aria-controls="shortcuts ? 'ob-tools' : undefined" @click="shortcuts = !shortcuts"
            >
              <Icon name="archive-restore" />已有模型或资料
              <Icon :name="shortcuts ? 'chevron-down' : 'chevron-right'" :size="16" />
            </button>
            <div v-if="shortcuts" id="ob-tools" class="ob-tools">
              <button type="button" @click="finishAndOpenSection('connections')"><Icon name="cpu" />连接主模型</button>
              <button type="button" @click="finishAndOpenPanel('importBundle')"><Icon name="file-down" />迁入备份</button>
              <button type="button" @click="finishAndOpenSection('sync')"><Icon name="smartphone" />局域网同步</button>
              <LegacyLibraryImport />
            </div>
          </div>
        </template>

        <template v-else-if="current === 'storage'">
          <h2 tabindex="-1" class="ob-title">数据保存位置</h2>
          <p class="ob-lead">选择一个磁盘，森屿会在 <code>MoriTavern-Data</code> 文件夹里保存角色卡、聊天记录和图片。</p>
          <DataLocationChooser :status="storageStatus" :busy="storageBusy" :disabled="restarting" @choose="confirmStorage" />
          <p v-if="restarting" role="status">保存成功，正在重启森屿…</p>
        </template>

        <template v-else-if="stepCopy">
          <nav v-if="progress" class="ob-steps" aria-label="教程进度">
            <button
              v-for="(id, index) in plan" :key="id" type="button"
              :aria-current="current === id ? 'step' : undefined"
              :disabled="blocked" @click="current = id"
            >
              <span>{{ index + 1 }}</span>{{ STEP_COPY[id].short }}
            </button>
          </nav>
          <h2 tabindex="-1" class="ob-title" data-dialog-initial>
            <span v-if="progress" class="ob-sr">{{ progress }}</span>{{ stepCopy.title }}
          </h2>

          <template v-if="current === 'r-card'">
            <p class="ob-lead">{{ stepCopy.lines[0] }}</p>
            <input
              ref="cardPicker" hidden type="file" :disabled="blocked || store.generating"
              :accept="isAndroid ? undefined : '.png,.json,.charx,.jpg,.jpeg,.webp'" @change="importCard"
            />
            <button
              type="button" class="ob-action ob-import" :disabled="blocked || store.generating"
              @click="cardPicker?.click()"
            >
              <Icon name="book-open-text" :size="22" />
              {{ cardBusy ? '正在导入…' : store.generating ? '生成结束后可导入' : '导入角色卡' }}
            </button>
            <p v-if="cardError" class="sv-feedback err" role="alert">{{ cardError }}</p>
            <p v-else-if="cardResult" class="ob-note" role="status">{{ cardResult }}</p>
            <p v-else class="ob-note">{{ stepCopy.lines[1] }}</p>
            <button
              v-if="stepCopy.nav" type="button" class="ob-link ob-goto"
              :disabled="blocked" @click="goSettings(stepCopy.nav)"
            >
              <Icon name="archive-restore" />{{ stepCopy.action }}
            </button>
          </template>

          <template v-else>
            <ol class="ob-lines">
              <li v-for="line in stepCopy.lines" :key="line">{{ line }}</li>
            </ol>
            <button v-if="stepCopy.nav" type="button" class="ob-action ob-goto" @click="goSettings(stepCopy.nav)">
              <Icon :name="current === 's-api' ? 'cpu' : 'book-open'" :size="19" />
              {{ stepCopy.action }}
            </button>
            <p v-if="stepCopy.tourNote" class="ob-note">{{ stepCopy.tourNote }}</p>
            <div v-if="current === 's-api'" class="ob-shortcuts">
              <button
                type="button" class="ob-link ob-reveal ob-guide" :aria-expanded="guideOpen"
                :aria-controls="guideOpen ? 'ob-guide-items' : undefined" @click="guideOpen = !guideOpen"
              >
                <Icon name="book-open" />使用指南
                <Icon :name="guideOpen ? 'chevron-down' : 'chevron-right'" :size="16" />
              </button>
              <div v-if="guideOpen" id="ob-guide-items" class="ob-extras" role="group" aria-label="使用指南">
                <button v-for="id in OPTIONAL_TUTORIAL" :key="id" type="button" @click="current = id">
                  {{ STEP_COPY[id].short }}
                </button>
                <button type="button" @click="finishAndOpenSection('extensions')">管理酒馆扩展</button>
              </div>
            </div>
          </template>
        </template>
        <p v-if="storageError" class="sv-feedback err" role="alert">{{ storageError }}</p>
      </div>

      <div class="ob-foot">
        <template v-if="current === 'welcome'">
          <button type="button" class="ob-button ob-skip-btn" @click="finish">直接进入酒馆</button>
          <button type="button" class="ob-button ob-solid ob-next" data-dialog-initial @click="startTutorial">
            开始教程<Icon name="chevron-right" :size="18" />
          </button>
        </template>
        <button
          v-else-if="current === 'storage'" type="button"
          class="ob-button" :disabled="blocked" @click="current = 'welcome'"
        >返回欢迎页</button>
        <template v-else-if="progress">
          <button
            type="button" class="ob-button" :disabled="blocked"
            @click="current = plan[position - 1] ?? 'welcome'"
          >{{ position === 0 ? '返回欢迎页' : '上一步' }}</button>
          <button v-if="position === plan.length - 1" type="button" class="ob-button ob-solid ob-next" @click="finish">进入酒馆</button>
          <button v-else type="button" class="ob-button ob-solid ob-next" :disabled="blocked" @click="current = plan[position + 1]">
            下一步<Icon name="chevron-right" :size="18" />
          </button>
        </template>
        <button v-else type="button" class="ob-button ob-solid" @click="current = 's-api'">返回指南</button>
      </div>
    </div>
  </div>
</template>

<style scoped src="./onboarding.css"></style>
