<script setup lang="ts">
// 设置区：路由体检与保缓存反指纹微扰（DATA_DIR/route_guard.json）
import { onMounted, ref, watch } from 'vue';
import {
  DEFAULT_ROUTE_GUARD_CONFIG,
  getRouteGuardConfig,
  updateRouteGuardConfig,
  type RouteGuardConfig,
} from '../../api/routeGuard';

const props = withDefaults(defineProps<{ show?: boolean }>(), { show: true });

const draft = ref<RouteGuardConfig>({ ...DEFAULT_ROUTE_GUARD_CONFIG });
const dirty = ref(false);
const loading = ref(false);
const saving = ref(false);
const feedback = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);

function markDirty(): void {
  dirty.value = true;
}

async function load(): Promise<void> {
  loading.value = true;
  feedback.value = null;
  try {
    draft.value = await getRouteGuardConfig();
    dirty.value = false;
  } catch (e) {
    feedback.value = { kind: 'err', text: `加载失败：${(e as Error).message}` };
  } finally {
    loading.value = false;
  }
}

async function save(): Promise<void> {
  saving.value = true;
  feedback.value = null;
  try {
    draft.value = await updateRouteGuardConfig(draft.value);
    dirty.value = false;
    feedback.value = { kind: 'ok', text: '已保存，下一轮主聊天立即生效' };
  } catch (e) {
    feedback.value = { kind: 'err', text: `保存失败：${(e as Error).message}` };
  } finally {
    saving.value = false;
  }
}

onMounted(() => {
  void load();
});

watch(
  () => props.show,
  (visible) => {
    if (visible && !loading.value && !dirty.value) {
      void load();
    }
  },
);
</script>

<template>
  <div v-show="props.show" class="sv-field">
    <div class="sv-field-label"><span class="sv-supreme red" /> 渠道体检</div>
    <p class="sv-note">
      只读检测公益站或上游接口是否静默换模、丢失原生思考签名或单包假流式吐出，零缓存损耗、绝不修改聊天历史。
    </p>

    <div class="sv-stack">
      <label class="kd-rg-check">
        <input v-model="draft.diagnostics_enabled" type="checkbox" @change="markDirty" />
        <span>启用只读渠道体检（记录真实响应模型、思考签名、分片数与首字耗时，零缓存损耗）</span>
      </label>

      <div class="sv-inp-row">
        <label class="sv-inp-tag">徽章显示</label>
        <select v-model="draft.show_badge_mode" class="sv-select" @change="markDirty">
          <option value="anomaly_only">仅异常时提示（推荐，V3 疑似降级 / V4 疑似换模才显示）</option>
          <option value="always">每条回复都显示（可点开查看完整 6 维实测证据）</option>
          <option value="off">隐藏底栏徽章</option>
        </select>
      </div>

      <label class="kd-rg-check">
        <input v-model="draft.isolate_side_requests" type="checkbox" @change="markDirty" />
        <span>副请求隔离（仅检测角色扮演主聊天，自动跳过生图副 API、反思与任务模式）</span>
      </label>

      <details class="kd-rg-exp">
        <summary class="kd-rg-exp-sum">高级实验项：出站尾部微扰（默认关闭，多数场景无效）</summary>
        <p class="sv-note kd-rg-exp-note">
          尾部微扰仅在末条用户消息末尾附极短字符以保住前缀缓存，对真实上游风控与路由分类器通常无效；建议保持关闭，优先依赖上方只读体检识别异常渠道。
        </p>
        <div class="sv-inp-row">
          <label class="sv-inp-tag">微扰档位</label>
          <select v-model="draft.perturb_mode" class="sv-select" @change="markDirty">
            <option value="off">关闭（默认，完全原样透传）</option>
            <option value="tail_imprint">保缓存尾部印记（仅在末条用户消息末尾附极短动态标记）</option>
            <option value="soft_space">行尾空格微扰（仅普通自然段行尾加普通空格，跳过代码与变量块）</option>
          </select>
        </div>
      </details>

      <div class="sv-btn-row">
        <button type="button" class="sv-btn primary sv-btn-fill" :disabled="saving || loading" @click="save">
          {{ saving ? '保存中…' : '保存渠道体检设置' }}
        </button>
      </div>
    </div>

    <div v-if="feedback" class="sv-feedback" :class="feedback.kind">{{ feedback.text }}</div>
  </div>
</template>

<style scoped>
.kd-rg-check {
  display: flex;
  align-items: flex-start;
  gap: var(--space-2);
  font-size: var(--text-sm);
  line-height: 1.5;
  color: var(--sv-ink);
  cursor: pointer;
}
.kd-rg-check input {
  margin-top: var(--space-1);
}
.kd-rg-exp {
  padding: var(--space-2) var(--space-3);
  border: 1px dashed var(--sv-border);
  border-radius: var(--radius);
}
.kd-rg-exp-sum {
  cursor: pointer;
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
}
.kd-rg-exp-note {
  margin: var(--space-2) 0;
}
</style>
