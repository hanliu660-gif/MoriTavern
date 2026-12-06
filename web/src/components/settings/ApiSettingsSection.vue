<script setup lang="ts">
// 设置区:API 设置(Base URL / Key / 模型选择 + 从 API 加载模型列表)。
// 从 SettingsModal.vue 双模板合并而来:两分支内容一致,统一为 embedded 版本。
// 状态由壳(SettingsModal)创建一次后经 prop 传入,保证与 ConnectionSection 共享同一份连接状态。
import { computed, onMounted, ref } from 'vue';
import { useAppStore } from '../../store';
import { storeToRefs } from 'pinia';
import type { useApiSettings } from '../../composables/useApiSettings';

const props = withDefaults(defineProps<{
  /** useApiSettings 的返回对象(壳共享实例) */
  state: ReturnType<typeof useApiSettings>;
  /** 是否显示(embedded 模式按 activeSection 切换;standalone 恒 true) */
  show?: boolean;
}>(), {
  show: true,
});

const {
  apiBaseUrl, apiKey, apiKeyMasked, hasApiKey, savingApi, apiFeedback,
  connInfo, models, switchingModel, refreshing, connecting, connFeedback,
  modelFeedback, connectionLoadError,
  loadApiSettings, onBaseUrlBlur, saveApi, refreshModelList, onModelChange, doConnect,
} = props.state;

// 当前模型(修复原模板引用了未定义变量 model 的隐患:原实现运行时回退 connInfo?.model)
const { model } = storeToRefs(useAppStore());
const modelFilter = ref('');
const allModels = computed(() => [...new Set([model.value, ...models.value])].filter(Boolean));
const filteredModels = computed(() => {
  const q = modelFilter.value.trim().toLowerCase();
  if (!q) return allModels.value;
  const matched = allModels.value.filter((m) => m.toLowerCase().includes(q));
  if (model.value && !matched.includes(model.value)) matched.unshift(model.value);
  return matched;
});

onMounted(() => {
  void loadApiSettings();
});
</script>

<template>
  <div v-show="props.show" class="sv-field">
    <div class="sv-field-label"><span class="sv-supreme red" /> API 设置</div>
    <div class="sv-stack">
      <div class="sv-inp-row">
        <label class="sv-inp-tag">BASE URL</label>
        <input
          v-model="apiBaseUrl"
          type="text"
          class="sv-input"
          placeholder="https://api.openai.com/v1"
          spellcheck="false"
          @blur="onBaseUrlBlur"
        />
      </div>
      <div class="sv-inp-row">
        <label class="sv-inp-tag">API KEY</label>
        <input
          v-model="apiKey"
          type="password"
          class="sv-input"
          :placeholder="hasApiKey ? `已配置 ${apiKeyMasked} · 留空保持现有` : '粘贴 API Key'"
          autocomplete="off"
          spellcheck="false"
        />
      </div>

      <!-- 模型选择（支持超过 12 个模型自动出现搜索过滤） -->
      <div v-if="allModels.length > 12" class="sv-inp-row">
        <label class="sv-inp-tag">筛选</label>
        <input
          v-model="modelFilter"
          type="search"
          class="sv-input"
          placeholder="输入关键词筛选模型（如 deepseek / gemini / claude）"
          spellcheck="false"
        />
      </div>
      <div class="sv-inp-row">
        <label class="sv-inp-tag">MODEL</label>
        <select
          class="sv-select"
          :value="model || connInfo?.model || ''"
          :disabled="switchingModel"
          @change="onModelChange"
        >
          <option value="" disabled>— 选择模型 —</option>
          <option v-for="m in filteredModels" :key="m" :value="m">
            {{ m }}
          </option>
        </select>
      </div>

      <!-- 合并操作行：保存 + 拉取模型 + 测试连接，不再单独拆一张只有两行的「后端连接」卡片 -->
      <div class="sv-btn-row">
        <button class="sv-btn primary sv-btn-fill" :disabled="savingApi" @click="saveApi">
          {{ savingApi ? '保存中...' : '保存 API 设置' }}
        </button>
        <button class="sv-btn ghost sv-btn-fill" :disabled="refreshing" @click="refreshModelList">
          {{ refreshing ? '加载中...' : '拉取模型列表' }}
        </button>
        <button class="sv-btn ghost" :disabled="connecting" @click="doConnect">
          {{ connecting ? '测试中...' : '测试连接' }}
        </button>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <code v-if="connInfo" class="sv-code" style="font-size: 11px">{{ connInfo.connector }}</code>
        <span v-if="models.length" class="sv-count">可用 {{ models.length }} 个模型（已缓存）</span>
      </div>
      <p class="sv-note">
        本区编辑的是<strong>默认连接</strong>；要多存几套或配置「全局默认副 API」，请在「连接配置」里管理。
        地址会自动补全协议与 /v1，Key 仅存本地服务端。
      </p>
    </div>
    <div v-if="connectionLoadError" class="sv-feedback err" role="alert">
      {{ connectionLoadError }}
      <button class="sv-btn ghost sv-btn-sm" @click="loadApiSettings">重试</button>
    </div>
    <div v-if="apiFeedback" class="sv-feedback" :class="apiFeedback.kind">{{ apiFeedback.text }}</div>
    <div v-if="modelFeedback" class="sv-feedback info">{{ modelFeedback }}</div>
    <div v-if="connFeedback" class="sv-feedback" :class="connFeedback.kind">{{ connFeedback.text }}</div>
  </div>
</template>
