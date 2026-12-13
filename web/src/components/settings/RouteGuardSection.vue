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

async function applyPgRecommended(): Promise<void> {
  draft.value = {
    ...draft.value,
    session_salt_mode: 'fixed',
    native_effort_guide: 'low',
    context_armor: 'compact',
    wire_json_escape: false,
    system_demote: false,
    stream_tool_carrier: false,
    perturb_mode: 'off',
  };
  await save('已一键开启并保存原生 PG 防路由推荐组合（固定加盐 + 算力引导头 + 内容级脱敏护甲 + 洁净线协议），下一轮主聊天立即生效');
}

async function resetPgPassthrough(): Promise<void> {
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
  await save('已切回全部原样透传并保存');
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

async function save(okText = '已保存，下一轮主聊天立即生效'): Promise<void> {
  saving.value = true;
  feedback.value = null;
  try {
    draft.value = await updateRouteGuardConfig(draft.value);
    dirty.value = false;
    feedback.value = { kind: 'ok', text: okText };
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
        <span>副请求隔离（仅作用于角色扮演主聊天，自动跳过生图副 API、反思与任务模式）</span>
      </label>

      <div class="kd-rg-group">
        <div class="kd-rg-group-head">
          <strong>原生防 PG 路由（无需装任何插件）</strong>
          <div class="kd-rg-quick-btns">
            <button type="button" class="sv-btn sv-btn-sm" @click="applyPgRecommended">
              一键开启推荐组合
            </button>
            <button type="button" class="sv-btn ghost sv-btn-sm" @click="resetPgPassthrough">
              全部原样透传
            </button>
          </div>
        </div>
        <p class="sv-note">
          在 Rust 后端出站层执行，双端原生生效且绝不修改本地聊天记录；用于降低公益站与 Google PG 将高阶模型（4A / 4H）静默降级路由的概率（受上游负载与账号影响，不保证 100% 必中）。
        </p>

        <div class="sv-inp-row">
          <label class="sv-inp-tag">前缀加盐</label>
          <select v-model="draft.session_salt_mode" class="sv-select" @change="markDirty">
            <option value="off">关闭（默认，原样发送顶部系统提示词）</option>
            <option value="fixed">同会话固定标识（推荐，打散公共预设哈希且 100% 保前缀缓存）</option>
            <option value="random">每轮随机标识（最强防静态前缀归桶，略降前缀缓存命中）</option>
          </select>
        </div>

        <div class="sv-inp-row">
          <label class="sv-inp-tag">算力引导头</label>
          <select v-model="draft.native_effort_guide" class="sv-select" @change="markDirty">
            <option value="off">关闭（默认，不注入算力与静默思考引导头）</option>
            <option value="low">低档 EFFORT 0.20（推荐，配套导演分镜协议，聊天底栏留「默认」走洁净线协议）</option>
            <option value="medium">中档 EFFORT 0.50（更深思考链，耗时略增）</option>
            <option value="high">高档 EFFORT 0.80（最长思考链，适合复杂长剧情）</option>
          </select>
        </div>

        <div class="sv-inp-row">
          <label class="sv-inp-tag">内容脱敏护甲</label>
          <select v-model="draft.context_armor" class="sv-select" @change="markDirty">
            <option value="off">关闭（默认，历史与输入原样直出）</option>
            <option value="compact">紧凑编码护甲（推荐，历史高敏词局部 ⟦U:HEX⟧ + ¦ 脱敏、末轮输入编码、PostSys=0 保缓存与去壳）</option>
          </select>
        </div>

        <label class="kd-rg-check">
          <input v-model="draft.system_demote" type="checkbox" @change="markDirty" />
          <span>系统词原位降权（将大段 system 原地转为 user，顶部仅留极简系统头，不挪动顺序且保前缀缓存）</span>
        </label>

        <label class="kd-rg-check">
          <input v-model="draft.wire_json_escape" type="checkbox" @change="markDirty" />
          <span>JSON 传输转义护甲（旧版兼容，跳过 model 字段；推荐优先使用上方「内容脱敏护甲」）</span>
        </label>

        <label class="kd-rg-check">
          <input v-model="draft.stream_tool_carrier" type="checkbox" @change="markDirty" />
          <span>流式无害工具位（无业务工具时附带 tool_choice: none 占位声明，保真流式防路由）</span>
        </label>
      </div>

      <details class="kd-rg-exp">
        <summary class="kd-rg-exp-sum">高级实验项：出站尾部微扰（默认关闭，旧版兼容）</summary>
        <p class="sv-note kd-rg-exp-note">
          尾部微扰仅在末条用户消息末尾附极短字符；如需对抗 PG 路由，优先使用上方「原生防 PG 路由」组合。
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
        <button type="button" class="sv-btn primary sv-btn-fill" :disabled="saving || loading" @click="save()">
          {{ saving ? '保存中…' : '保存渠道体检与防路由设置' }}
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
