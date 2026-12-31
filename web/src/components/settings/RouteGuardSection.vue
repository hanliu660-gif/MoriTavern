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
const saved = ref<RouteGuardConfig | null>(null);
const diagnosticsDirty = ref(false);
const rulesDirty = ref(false);
const rulesOpen = ref(false);
const loading = ref(false);
const saving = ref(false);
const feedback = ref<{ kind: 'ok' | 'err'; text: string } | null>(null);

function markDirty(): void {
  rulesDirty.value = true;
  feedback.value = null;
}

function resetPgPassthrough(): void {
  draft.value = {
    ...draft.value,
    session_salt_mode: 'off',
    native_effort_guide: 'off',
    context_armor: 'off',
    system_demote: false,
    wire_json_escape: false,
    stream_tool_carrier: false,
    perturb_mode: 'off',
  };
  markDirty();
}

async function load(): Promise<void> {
  loading.value = true;
  feedback.value = null;
  try {
    const current = await getRouteGuardConfig();
    if (!rulesDirty.value && !diagnosticsDirty.value) {
      saved.value = current;
      draft.value = { ...current };
    }
  } catch (e) {
    feedback.value = { kind: 'err', text: `加载失败：${(e as Error).message}` };
  } finally {
    loading.value = false;
  }
}

function withDiagnostics(base: RouteGuardConfig, from: RouteGuardConfig): RouteGuardConfig {
  return { ...base, diagnostics_enabled: from.diagnostics_enabled, show_badge_mode: from.show_badge_mode };
}

async function save(group: 'diagnostics' | 'rules'): Promise<void> {
  if (!saved.value || saving.value || loading.value) return;
  saving.value = true;
  feedback.value = null;
  try {
    // 接口接收整份配置。重新读取另一组的已保存值，不能把另一组没提交的草稿一起写入。
    const current = await getRouteGuardConfig();
    const diagnostic = group === 'diagnostics';
    const next = diagnostic ? withDiagnostics(current, draft.value) : withDiagnostics(draft.value, current);
    const result = await updateRouteGuardConfig(next);
    saved.value = result;
    if (diagnostic) diagnosticsDirty.value = false;
    else rulesDirty.value = false;
    draft.value = rulesDirty.value ? withDiagnostics(draft.value, result)
      : diagnosticsDirty.value ? withDiagnostics(result, draft.value) : { ...result };
    feedback.value = { kind: 'ok', text: diagnostic ? '诊断偏好已保存。发送规则未改变。' : '规则已保存，从下一轮主聊天生效。' };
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
    if (visible && !loading.value && !saving.value && !rulesDirty.value && !diagnosticsDirty.value) {
      void load();
    }
  },
);
</script>

<template>
  <div v-show="props.show" class="sv-field">
    <div class="sv-field-label"><span class="sv-supreme red" /> 渠道体检 · 只读诊断</div>
    <p class="sv-note">
      查看回复附带的模型、流式分片和首字耗时。点击回复下方的徽章可查看报告。刷新这里只读取已保存的偏好，不发起聊天。
    </p>

    <button type="button" class="sv-btn ghost sv-btn-sm" data-refresh :disabled="loading || saving || rulesDirty || diagnosticsDirty" @click="load">刷新诊断偏好</button>
    <fieldset class="sv-stack kd-rg-fields" :disabled="loading || saving || !saved">
      <label class="kd-rg-check">
        <input v-model="draft.diagnostics_enabled" type="checkbox" @change="diagnosticsDirty = true; feedback = null" />
        <span>为后续回复记录诊断信息</span>
      </label>

      <div class="sv-inp-row">
        <label class="sv-inp-tag">徽章显示</label>
        <select v-model="draft.show_badge_mode" class="sv-select" @change="diagnosticsDirty = true; feedback = null">
          <option value="anomaly_only">仅异常时提示（推荐，V3 疑似降级 / V4 疑似换模才显示）</option>
          <option value="always">每条回复都显示（可点开查看完整 6 维实测证据）</option>
          <option value="off">隐藏底栏徽章</option>
        </select>
      </div>

      <button type="button" class="sv-btn primary" data-save-diagnostics :disabled="!diagnosticsDirty" @click="save('diagnostics')">保存诊断偏好</button>
      <button type="button" class="sv-btn ghost" data-rules :aria-expanded="rulesOpen" @click="rulesOpen = !rulesOpen">
        {{ rulesOpen ? '收起' : '查看' }}请求处理规则{{ rulesDirty ? '（未保存）' : '' }}
      </button>
      <template v-if="rulesOpen">
      <div class="kd-rg-group">
        <div class="kd-rg-group-head">
          <strong>请求处理规则</strong>
          <button type="button" class="sv-btn ghost sv-btn-sm" data-reset @click="resetPgPassthrough">恢复原样发送</button>
        </div>
        <p class="sv-note">
          保存后会改变下一轮主聊天发给模型的内容或格式，可能影响回复与缓存。本地聊天记录保留。要停用这些处理，请选「恢复原样发送」再保存规则。
        </p>
        <label class="kd-rg-check">
          <input v-model="draft.isolate_side_requests" type="checkbox" @change="markDirty" />
          <span>只处理酒馆主聊天，跳过生图、反思等请求</span>
        </label>

        <div class="sv-inp-row">
          <label class="sv-inp-tag">前缀加盐</label>
          <select v-model="draft.session_salt_mode" class="sv-select" @change="markDirty">
            <option value="off">关闭（默认，原样发送顶部系统提示词）</option>
            <option value="fixed">同会话固定标识（会在系统提示词中加入标识）</option>
            <option value="random">每轮随机标识（最强防静态前缀归桶，略降前缀缓存命中）</option>
          </select>
        </div>

        <div class="sv-inp-row">
          <label class="sv-inp-tag">算力引导头</label>
          <select v-model="draft.native_effort_guide" class="sv-select" @change="markDirty">
            <option value="off">关闭（默认，不注入算力与静默思考引导头）</option>
            <option value="low">低档 EFFORT 0.20（附加引导信息）</option>
            <option value="medium">中档 EFFORT 0.50（更深思考链，耗时略增）</option>
            <option value="high">高档 EFFORT 0.80（最长思考链，适合复杂长剧情）</option>
          </select>
        </div>

        <div class="sv-inp-row">
          <label class="sv-inp-tag">内容脱敏护甲</label>
          <select v-model="draft.context_armor" class="sv-select" @change="markDirty">
            <option value="off">关闭（默认，历史与输入原样直出）</option>
            <option value="compact">紧凑编码护甲（改写部分历史文字并对末轮输入编码）</option>
          </select>
        </div>

        <label class="kd-rg-check">
          <input v-model="draft.system_demote" type="checkbox" @change="markDirty" />
          <span>系统词原位降权（将大段 system 原地转为 user，顶部仅留极简系统头，不挪动顺序且保前缀缓存）</span>
        </label>

        <label class="kd-rg-check">
          <input v-model="draft.wire_json_escape" type="checkbox" @change="markDirty" />
          <span>JSON 传输转义护甲（旧版兼容，跳过 model 字段）</span>
        </label>

        <label class="kd-rg-check">
          <input v-model="draft.stream_tool_carrier" type="checkbox" @change="markDirty" />
          <span>流式无害工具位（无业务工具时附带 tool_choice: none 占位声明）</span>
        </label>
      </div>

      <details class="kd-rg-exp">
        <summary class="kd-rg-exp-sum">高级实验项：出站尾部微扰（默认关闭，旧版兼容）</summary>
        <p class="sv-note kd-rg-exp-note">
          启用后会修改发给模型的文字。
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

      <button type="button" class="sv-btn primary sv-btn-fill" data-apply :disabled="!rulesDirty" @click="save('rules')">
        {{ saving ? '保存中…' : '保存请求处理规则' }}
      </button>
      </template>
      <span v-if="rulesDirty || diagnosticsDirty" class="sv-note">仍未保存的改动 · {{ [diagnosticsDirty && '诊断偏好', rulesDirty && '请求处理规则'].filter(Boolean).join('、') }}</span>
    </fieldset>

    <div v-if="feedback" class="sv-feedback" :class="feedback.kind">{{ feedback.text }}</div>
  </div>
</template>

<style scoped>
.kd-rg-fields { min-width: 0; border: 0; padding: 0; margin: 0; }
.kd-rg-fields select { max-width: 100%; }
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
.kd-rg-group {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3);
  border: 1px solid var(--sv-border);
  border-radius: var(--radius);
  background: var(--sv-surface-subtle, var(--sv-surface));
}
.kd-rg-group-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  font-size: var(--text-sm);
  color: var(--sv-ink);
}
.kd-rg-quick-btns {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--space-1-5);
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
