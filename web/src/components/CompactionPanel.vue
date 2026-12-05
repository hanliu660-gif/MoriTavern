<script setup lang="ts">
// 会话压缩面板：对标社区最佳实践（Summaryception 分层归档 + Amily2 副 API + 可视可编辑纠偏 + 前缀保缓存）。
// 挂入「记忆库 → 会话压缩」分页，与长期记忆、结构化记忆表格统一收口。
import { computed, onMounted, ref, watch } from 'vue';
import { useAppStore } from '../store';
import { getSettings } from '../api/settings';
import {
  clearCompaction,
  consolidateCompaction,
  getCompactionStatus,
  rollbackCompaction,
  runCompactionNow,
  saveCompactionPrefs,
  updateCompactionSummary,
  type CompactionPrefs,
  type CompactionStatus,
} from '../api/compaction';

const props = defineProps<{
  sessionId: string | null;
}>();

const store = useAppStore();
const connections = ref<Array<{ id: string; name: string; model: string }>>([]);

const loading = ref(false);
const busy = ref(false);
const showAdvanced = ref(false);
const showHistory = ref(false);
const feedback = ref('');
const feedbackErr = ref(false);

const status = ref<CompactionStatus | null>(null);
const draftSummary = ref('');
const summaryDirty = ref(false);

const prefs = ref<CompactionPrefs>({
  connection_id: '',
  model_override: '',
  custom_prompt: '',
  consolidate_prompt: '',
  disable_rp_snip: true,
  strip_tags: true,
  auto_consolidate_segments: 6,
});

const localMode = ref<'off' | 'manual' | 'auto'>('off');
const localKeepRecent = ref(12);
const localThreshold = ref(0.8);

const needConsolidateHint = computed(() => {
  const segs = status.value?.latest?.segment_count ?? 0;
  const lim = prefs.value.auto_consolidate_segments;
  return lim > 0 && segs >= lim;
});

function setNotice(text: string, isErr = false): void {
  feedback.value = text;
  feedbackErr.value = isErr;
}

async function loadStatus(): Promise<void> {
  loading.value = true;
  try {
    const res = await getCompactionStatus(props.sessionId ?? '');
    status.value = res;
    prefs.value = { ...res.prefs };
    draftSummary.value = res.latest?.summary ?? '';
    summaryDirty.value = false;
    localMode.value = res.mode;
    localKeepRecent.value = res.keep_recent;
    localThreshold.value = res.threshold;
  } catch (e) {
    setNotice(`加载压缩状态失败：${(e as Error).message}`, true);
  } finally {
    loading.value = false;
  }
}

async function onCompactNow(): Promise<void> {
  if (!props.sessionId) {
    setNotice('请先打开一个角色会话', true);
    return;
  }
  busy.value = true;
  setNotice('');
  try {
    const res = await runCompactionNow(props.sessionId, localKeepRecent.value);
    if (res.compacted) {
      setNotice('增量压缩完成：旧摘要前缀原样保留，新剧情已追加至尾部（原文可随时恢复）');
      await loadStatus();
    } else {
      setNotice(`暂无可压缩的新增楼层（当前保留最近 ${localKeepRecent.value} 条原文）`);
    }
  } catch (e) {
    setNotice(`压缩失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onSaveEditedSummary(): Promise<void> {
  if (!props.sessionId) return;
  busy.value = true;
  setNotice('');
  try {
    await updateCompactionSummary(props.sessionId, draftSummary.value);
    summaryDirty.value = false;
    setNotice('已保存人工修订的摘要正文，下轮对话将立即生效');
    await loadStatus();
  } catch (e) {
    setNotice(`保存摘要失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onConsolidate(): Promise<void> {
  if (!props.sessionId) return;
  busy.value = true;
  setNotice('');
  try {
    await consolidateCompaction(props.sessionId);
    setNotice('大总结归档完成：已将多段小总结合并提炼为紧凑章节档案');
    await loadStatus();
  } catch (e) {
    setNotice(`大总结归档失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onRollback(): Promise<void> {
  if (!props.sessionId) return;
  busy.value = true;
  setNotice('');
  try {
    const res = await rollbackCompaction(props.sessionId);
    setNotice(res.rolled_back ? '已回退至上一次压缩快照' : '当前没有可回退的压缩快照');
    await loadStatus();
  } catch (e) {
    setNotice(`回退失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onClearAll(): Promise<void> {
  if (!props.sessionId) return;
  busy.value = true;
  setNotice('');
  try {
    const res = await clearCompaction(props.sessionId);
    setNotice(res.cleared ? '已清空压缩摘要并恢复全部原文历史' : '当前无压缩摘要，无需恢复');
    await loadStatus();
  } catch (e) {
    setNotice(`恢复失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

async function onSaveStrategy(): Promise<void> {
  busy.value = true;
  setNotice('');
  try {
    const keep = Math.max(2, Math.min(200, Math.round(localKeepRecent.value || 12)));
    const thr = Math.max(0.5, Math.min(0.95, Number(localThreshold.value) || 0.8));
    localKeepRecent.value = keep;
    localThreshold.value = thr;

    await saveCompactionPrefs({ ...prefs.value });
    // 同步基础模式/保留条数/阈值到核心设置
    await store.queueSettingsSave({
      compaction_mode: localMode.value,
      compaction_keep_recent: keep,
      compaction_threshold: thr,
    });
    await store.loadSettings();
    setNotice('副 API 与压缩策略已保存');
    await loadStatus();
  } catch (e) {
    setNotice(`保存配置失败：${(e as Error).message}`, true);
  } finally {
    busy.value = false;
  }
}

function applyKeepPreset(n: number): void {
  localKeepRecent.value = n;
}

onMounted(() => {
  void getSettings()
    .then((s) => {
      connections.value = (s.connections ?? []).map((c) => ({
        id: c.id,
        name: c.name || c.id,
        model: c.model || '',
      }));
    })
    .catch(() => {});
});

watch(
  () => props.sessionId,
  () => {
    void loadStatus();
  },
  { immediate: true },
);
</script>

<template>
  <div class="kd-cmp-wrap">
    <!-- 顶部楼层覆盖概览 -->
    <div class="kd-cmp-stats">
      <div class="kd-cmp-stat">
        <span class="kd-cmp-k">会话总楼层</span>
        <strong class="sv-tnum">{{ status?.total_messages ?? 0 }}</strong>
      </div>
      <div class="kd-cmp-stat">
        <span class="kd-cmp-k">已折入摘要</span>
        <strong class="sv-tnum">{{ status?.compacted_messages ?? 0 }}</strong>
      </div>
      <div class="kd-cmp-stat">
        <span class="kd-cmp-k">保留原文</span>
        <strong class="sv-tnum">{{ status?.kept_messages ?? 0 }}</strong>
      </div>
      <div class="kd-cmp-stat">
        <span class="kd-cmp-k">待可压缩</span>
        <strong class="sv-tnum">{{ status?.pending_compactable ?? 0 }}</strong>
      </div>
    </div>

    <div v-if="needConsolidateHint" class="sv-feedback info">
      当前已累积 {{ status?.latest?.segment_count }} 段小总结（约 {{ status?.latest?.char_count }} 字），建议执行一次「大总结归档」压缩重复琐事，保持上下文清爽。
    </div>

    <!-- 核心操作行 -->
    <div class="kd-cmp-actions">
      <button
        type="button"
        class="sv-btn primary sv-btn-sm"
        :disabled="busy || loading || !props.sessionId"
        @click="onCompactNow"
      >{{ busy ? '处理中…' : '⚡ 立即增量压缩' }}</button>
      <button
        type="button"
        class="sv-btn ghost sv-btn-sm"
        :disabled="busy || !status?.latest"
        title="把多段累积的小总结提炼成紧凑的编年体章节大总结（Summaryception 归档思路）"
        @click="onConsolidate"
      >大总结归档</button>
      <button
        type="button"
        class="sv-btn ghost sv-btn-sm"
        :disabled="busy || !status?.latest"
        title="仅撤销最新一次压缩快照，保留更早的摘要"
        @click="onRollback"
      >回退上一段</button>
      <button
        type="button"
        class="sv-btn ghost sv-btn-sm"
        :disabled="busy || !status?.latest"
        title="删除全部摘要行，立即恢复 100% 原始楼层历史"
        @click="onClearAll"
      >恢复完整历史</button>
      <button
        type="button"
        class="sv-btn ghost sv-btn-sm kd-cmp-cfg-toggle"
        @click="showAdvanced = !showAdvanced"
      >{{ showAdvanced ? '收起策略与副 API ▴' : '副 API 与压缩策略 ▾' }}</button>
    </div>

    <div v-if="feedback" class="sv-feedback" :class="feedbackErr ? 'err' : 'ok'" role="status">
      {{ feedback }}
    </div>

    <!-- 可视可编辑摘要区（彻底告别黑盒） -->
    <section class="kd-cmp-card">
      <div class="kd-cmp-card-head">
        <strong>当前注入的剧情摘要（可直接手动修订纠偏）</strong>
        <span v-if="status?.latest" class="kd-cmp-meta">
          {{ status.latest.segment_count }} 段 · {{ status.latest.char_count }} 字 · 模型：{{ status.latest.model || '默认' }}
        </span>
      </div>

      <template v-if="status?.latest">
        <textarea
          v-model="draftSummary"
          rows="8"
          class="sv-textarea kd-cmp-editor"
          placeholder="这里展示模型可见的历史压缩摘要，发现错漏可直接修改并保存…"
          @input="summaryDirty = true"
        />
        <div class="kd-cmp-editor-foot">
          <span class="sv-note">
            增量压缩冻结旧摘要前缀，保护 Prompt Cache；原文从未删除，可随时回退或恢复。
          </span>
          <button
            type="button"
            class="sv-btn primary sv-btn-sm"
            :disabled="busy || !summaryDirty"
            @click="onSaveEditedSummary"
          >{{ summaryDirty ? '保存修订' : '已同步' }}</button>
        </div>
      </template>
      <div v-else class="kd-cmp-empty">
        <p v-if="!props.sessionId">打开一个角色会话后，可在此查看、编辑或增量压缩该会话的历史摘要。</p>
        <p v-else>当前会话尚无压缩摘要，全部 {{ status?.total_messages ?? 0 }} 条原文正直接送给模型。长剧情需要省 Token 或防失忆时，点上方「⚡ 立即增量压缩」即可（无需先改模式开关）。</p>
      </div>
    </section>

    <!-- 历史快照回溯 -->
    <section v-if="(status?.history.length ?? 0) > 0" class="kd-cmp-card">
      <button
        type="button"
        class="kd-cmp-collapse-btn"
        @click="showHistory = !showHistory"
      >
        <strong>历史压缩快照（{{ status?.history.length }}）</strong>
        <span>{{ showHistory ? '收起 ▴' : '展开 ▾' }}</span>
      </button>
      <div v-if="showHistory" class="kd-cmp-hist-list">
        <div v-for="item in status?.history" :key="item.upto_message_id" class="kd-cmp-hist-row">
          <span>截止消息 #{{ item.upto_message_id }}</span>
          <span>{{ item.segment_count }} 段 · {{ item.char_count }} 字</span>
          <span>{{ item.model || '默认' }}</span>
          <span class="sv-note">{{ item.created_at ? new Date(item.created_at).toLocaleString('zh-CN', { hour12: false }) : '' }}</span>
        </div>
      </div>
    </section>

    <!-- 副 API 与压缩策略抽屉 -->
    <section v-if="showAdvanced" class="kd-cmp-card kd-cmp-adv">
      <div class="kd-cmp-card-head">
        <strong>副 API 与压缩策略</strong>
        <span class="sv-note">建议指定便宜快速的副模型（如 Flash / DeepSeek），省主模型额度且不拖慢聊天</span>
      </div>

      <div class="sv-inp-row">
        <label class="sv-inp-tag">副 API 连接</label>
        <select v-model="prefs.connection_id" class="sv-select">
          <option value="">跟随当前主连接</option>
          <option v-for="c in connections" :key="c.id" :value="c.id">
            {{ c.name || c.id }}（{{ c.model || '未填模型' }}）
          </option>
        </select>
      </div>

      <div class="sv-inp-row">
        <label class="sv-inp-tag">副模型覆盖</label>
        <input
          v-model="prefs.model_override"
          type="text"
          class="sv-input"
          placeholder="留空用所选连接默认模型；可填如 gemini-2.5-flash / deepseek-chat"
          spellcheck="false"
        />
      </div>

      <div class="sv-inp-row">
        <label class="sv-inp-tag">触发方式</label>
        <select v-model="localMode" class="sv-select">
          <option value="off">仅按需手动点击（默认）</option>
          <option value="manual">手动模式（同按需点击）</option>
          <option value="auto">自动模式（上下文达阈值自动增量压缩）</option>
        </select>
      </div>

      <div class="sv-inp-row">
        <label class="sv-inp-tag">保留最近楼层</label>
        <input
          v-model.number="localKeepRecent"
          type="number"
          min="2"
          max="200"
          class="sv-input inject-num"
        />
        <div class="kd-cmp-presets">
          <button type="button" class="kd-cmp-chip" @click="applyKeepPreset(6)">6 条</button>
          <button type="button" class="kd-cmp-chip" @click="applyKeepPreset(12)">12 条（推荐 RP）</button>
          <button type="button" class="kd-cmp-chip" @click="applyKeepPreset(20)">20 条</button>
        </div>
      </div>

      <div v-if="localMode === 'auto'" class="sv-inp-row">
        <label class="sv-inp-tag">自动触发水位</label>
        <input
          v-model.number="localThreshold"
          type="range"
          min="0.5"
          max="0.95"
          step="0.05"
          class="sv-range"
        />
        <output class="sv-tnum">{{ Math.round(localThreshold * 100) }}%</output>
      </div>

      <div class="sv-inp-row">
        <label class="sv-inp-tag">归档提醒段数</label>
        <input
          v-model.number="prefs.auto_consolidate_segments"
          type="number"
          min="0"
          max="50"
          class="sv-input inject-num"
        />
        <span class="sv-note">累积满多少段小总结后提示「大总结归档」（0 = 不提醒）</span>
      </div>

      <label class="kd-cmp-check">
        <input v-model="prefs.disable_rp_snip" type="checkbox" />
        <span>保护角色扮演长文：禁用 60% 水位暴力字符裁剪（防止长文正文被静默替换成 `[该消息已裁剪]`）</span>
      </label>

      <label class="kd-cmp-check">
        <input v-model="prefs.strip_tags" type="checkbox" />
        <span>总结前自动清洗 &lt;think&gt;、折叠块、生图标签与状态栏 HTML，并使用真实面具名与角色名</span>
      </label>

      <div class="kd-cmp-prompt-field">
        <label class="sv-note">自定义小总结提示词（留空使用内置 RP 优化模板）</label>
        <textarea
          v-model="prefs.custom_prompt"
          rows="3"
          class="sv-textarea"
          placeholder="留空即用默认模板：保留人物关系、关键事件因果、当前情境、未完成伏笔与约定…"
        />
      </div>

      <div class="kd-cmp-prompt-field">
        <label class="sv-note">自定义大总结归档提示词（留空使用内置编年体章节归档模板）</label>
        <textarea
          v-model="prefs.consolidate_prompt"
          rows="3"
          class="sv-textarea"
          placeholder="留空即用默认归档模板：将多段小总结精炼压缩 40%~60%，保留核心因果与最新状态…"
        />
      </div>

      <div class="sv-btn-row">
        <button type="button" class="sv-btn primary sv-btn-sm" :disabled="busy" @click="onSaveStrategy">
          保存副 API 与策略
        </button>
      </div>
    </section>
  </div>
</template>

<style scoped>
.kd-cmp-wrap {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.kd-cmp-stats {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: var(--space-2);
}
@media (max-width: 560px) {
  .kd-cmp-stats {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
.kd-cmp-stat {
  display: flex;
  flex-direction: column;
  gap: calc(var(--space-1) / 2);
  padding: var(--space-2) var(--space-2-5);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-surface-elevated);
}
.kd-cmp-k {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.kd-cmp-stat strong {
  font-size: var(--text-base);
  color: var(--sv-ink);
}
.kd-cmp-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}
.kd-cmp-cfg-toggle {
  margin-left: auto;
}
.kd-cmp-card {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3);
  border-radius: var(--radius);
  border: var(--bw-thin) solid var(--sv-line-strong);
  background: var(--sv-surface-elevated);
}
.kd-cmp-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink);
}
.kd-cmp-meta {
  font-size: var(--text-2xs);
  color: var(--sv-ink-faint);
}
.kd-cmp-editor {
  width: 100%;
  min-height: 150px;
  font-size: var(--text-xs);
  line-height: 1.7;
  resize: vertical;
}
.kd-cmp-editor-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
}
.kd-cmp-empty {
  padding: var(--space-3) var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  line-height: 1.7;
}
.kd-cmp-collapse-btn {
  display: flex;
  align-items: center;
  justify-content: space-between;
  width: 100%;
  padding: 0;
  border: 0;
  background: transparent;
  color: var(--sv-ink);
  font-size: var(--text-xs);
  cursor: pointer;
}
.kd-cmp-hist-list {
  display: flex;
  flex-direction: column;
  gap: var(--space-1-5);
}
.kd-cmp-hist-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2-5);
  padding: var(--space-1-5) var(--space-2);
  border-radius: calc(var(--radius) * 0.7);
  background: var(--sv-bg);
  font-size: var(--text-2xs);
  color: var(--sv-ink-soft);
}
.kd-cmp-presets {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1);
}
.kd-cmp-chip {
  padding: calc(var(--space-1) / 2) var(--space-2);
  border-radius: 999px;
  border: var(--bw-thin) solid var(--sv-line);
  background: var(--sv-bg);
  color: var(--sv-ink-soft);
  font-size: var(--text-2xs);
  cursor: pointer;
}
.kd-cmp-chip:hover {
  border-color: var(--sv-pink-deep);
  color: var(--sv-pink-deep);
}
.kd-cmp-check {
  display: flex;
  align-items: flex-start;
  gap: var(--space-2);
  font-size: var(--text-xs);
  color: var(--sv-ink-soft);
  line-height: 1.5;
  cursor: pointer;
}
.kd-cmp-check input {
  margin-top: calc(var(--space-1) / 2);
  flex-shrink: 0;
}
.kd-cmp-prompt-field {
  display: flex;
  flex-direction: column;
  gap: var(--space-1);
}
</style>
