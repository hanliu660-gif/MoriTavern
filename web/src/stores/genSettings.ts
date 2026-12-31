// 酒馆生成参数、角色提示词与配置保存。
import { defineStore } from 'pinia';
import { ref } from 'vue';
import * as api from '../api';
import { useModelConnStore } from './modelConn';
import {
  notifyRenderHtmlDefault,
  registerSettingsSaver,
} from './storeBridge';

export const useGenSettingsStore = defineStore('app.genSettings', () => {
  // ===== 生成参数 =====
  const temperature = ref(0.8);
  const topP = ref(0.9);
  const maxTokens = ref(1024);
  /** 上下文窗口上限(token):历史超出后按时间裁剪(服务端执行;最低 64K,上限 1M) */
  const maxContextTokens = ref(65536);
  /** 酒馆工具循环轮次上限 */
  const maxToolRounds = ref(32);
  /** 工具循环历史保留的最近完整轮数(TPROF-2 起服务端默认 16,1..=32) */
  const toolHistoryKeepRounds = ref(16);
  /** 工具循环历史 token 预算(TPROF-2 起服务端默认 131072;0 = 禁用预算闸门) */
  const toolHistoryBudgetTokens = ref(131072);
  /** 单次生成的 token 预算(服务端默认 0 = 关闭;HB-1 成本护栏) */
  const sessionTokenBudget = ref(0);
  /** 预算超限动作:warn(只提示一次,默认)/ stop(停止本轮工具循环) */
  const sessionBudgetAction = ref<'warn' | 'stop'>('warn');
  /** 语义熔断窗口(服务端默认 16) */
  const loopGuardSemanticWindow = ref(16);
  /** 语义熔断同工具调用次数下限(服务端默认 12;0 = 关闭) */
  const loopGuardSemanticMinCalls = ref(12);
  /** 语义熔断输出指纹去重上限(服务端默认 2) */
  const loopGuardSemanticMaxDistinct = ref(2);
  /** 变量两步生成独立模型(空串 = 与正文共用;HB-7) */
  const mvuModel = ref('');
  /** 变量两步生成独立温度输入(空串 = 跟随内置 0.3;保存时映射为清除哨兵) */
  const mvuTemperatureInput = ref('');
  /** 上下文压缩模式(off / manual / auto;服务端默认 off) */
  const compactionMode = ref<'off' | 'manual' | 'auto'>('off');
  /** 上下文压缩触发阈值(0.5..=0.95;服务端默认 0.8) */
  const compactionThreshold = ref(0.8);
  /** 压缩后保留的最近消息条数(2..=200;服务端默认 4,越界钳回默认) */
  const compactionKeepRecent = ref(4);
  /** snip 零成本裁剪的超长消息阈值(字节;0 = 禁用,上限 1MB;服务端默认 8192) */
  const compactionSnipBytes = ref(8192);
  /** 跨会话记忆蒸馏开关(服务端默认 false;关闭时蒸馏端点返回 400 带指引) */
  const memoryDistillEnabled = ref(false);
  /** 每次注入提示词的记忆条数上限(0..=50;服务端默认 8) */
  const memoryInjectLimit = ref(8);
  /** 记忆槽字符预算(0..=20000;0 = 不限制;服务端默认 2000):按精选排序累积到预算即停 */
  const memoryInjectCharBudget = ref(2000);
  /** 每角色记忆容量上限(0..=10000;0 = 不淘汰;服务端默认 200):超出后最低分条目置 selected=0 */
  const memoryMaxEntries = ref(200);
  /** 剧情推演词条同步·角色档(RPFLOW-2;服务端默认 true):deep/agent 归档步可更新
   *  「绑定到当前角色的世界书 + 角色卡内嵌条目」中的绿灯(触发)词条;
   *  命中蓝灯(常驻)条目时不改写,改为新建绿灯条目 */
  const worldbookSyncCharacterEnabled = ref(false);
  /** 剧情推演词条同步·全局档(RPFLOW-2;服务端默认 false = 关闭):同上,作用范围为
   *  全局世界书(未绑定角色);默认关——全局书常服务多个角色,改动影响面更大 */
  const worldbookSyncGlobalEnabled = ref(false);
  /** 回退快照(undo)开关(批次 6.1b;服务端默认 true):开时写工具执行前自动存档 */
  const undoEnabled = ref(true);

  const agentSystemPrompt = ref('');
  const settingsError = ref('');
  /** mvu 变量状态注入位置(user_tail 默认缓存友好 / system 兼容) */
  const mvuVarsPosition = ref<'system' | 'user_tail'>('user_tail');
  /** 反思提示词(空 = 机械规则检查;非空 = 反思步骤调用 LLM 判定) */
  const reflectPrompt = ref('');
  /** 复杂模式预设尾部提示词(空 = 禁用;位置0 尾部) */
  const presetTailPrompt = ref('');
  /** 预设尾部提示词注入角色(user / assistant) */
  const presetTailRole = ref<'user' | 'assistant'>('user');
  /** 反思失败建议的可选补充说明(主体建议由引擎自动生成,注入位置0 内预设尾部之前;空 = 仅自动建议) */
  const reflectAdvicePrompt = ref('');
  /** 反思失败建议注入角色(user / assistant) */
  const reflectAdviceRole = ref<'user' | 'assistant'>('user');


  /** 文学能力包开关(服务端默认 false = 关闭;LIT-1)。酒馆创作设置。
   *  开启后角色扮演侧**缺省**提示词取文学增强版、并追加两段文学注入;
   *  用户在提示词框自定义过则自定义值优先,本开关只影响默认值。纯扁平字段。 */
  const literaryBundleEnabled = ref(false);

  /** 文学包文风预设(LIT-6;空串 = 不注入)。取值见服务端常量清单(四档);
   *  未知取值服务端 400,故前端只经下拉常量给值。仅作用于酒馆的分层提示词。 */
  const literaryStylePreset = ref('');

  /** 文学包长程一致性推荐档(LIT-7;空串 = 不改变)。选档会写入压缩三项数值,
   *  选回空串由服务端按写入前快照恢复(与「恢复默认值」不同)。 */
  const literaryRecommendPreset = ref('');

  // ===== 提示词注入(简单模式 + 楼层系统;全局配置) =====
  const promptInject = ref<api.PromptInjectConfig | null>(null);

  /**
   * 把整份运行期设置回填到 store(load 与 save 响应用同一条路径)。
   *
   * 数值/枚举字段统一兜底默认值:后端异常响应(缺字段/null)不得污染 store 打崩渲染。
   * `model` 不在本函数内:load 只在为空时回填、save 无条件覆盖,两种语义由调用方各自处理。
   */
  function applyRuntimeSettings(s: api.RuntimeSettings, partial = false): void {
    temperature.value = s.default_temperature ?? 0.8;
    topP.value = s.default_top_p ?? 0.9;
    maxTokens.value = s.default_max_tokens ?? 1024;
    maxContextTokens.value = s.max_context_tokens ?? 65536;
    maxToolRounds.value = s.max_tool_rounds ?? 32;
    toolHistoryKeepRounds.value = s.tool_history_keep_rounds ?? 16;
    toolHistoryBudgetTokens.value = s.tool_history_budget_tokens ?? 131072;
    sessionTokenBudget.value = s.session_token_budget ?? 0;
    sessionBudgetAction.value = s.session_budget_action === 'stop' ? 'stop' : 'warn';
    loopGuardSemanticWindow.value = s.loop_guard_semantic_window ?? 16;
    loopGuardSemanticMinCalls.value = s.loop_guard_semantic_min_calls ?? 12;
    loopGuardSemanticMaxDistinct.value = s.loop_guard_semantic_max_distinct ?? 2;
    mvuModel.value = s.mvu_model ?? '';
    mvuTemperatureInput.value =
      typeof s.mvu_temperature === 'number' ? String(s.mvu_temperature) : '';
    agentSystemPrompt.value = s.agent_system_prompt ?? '';
    mvuVarsPosition.value = (s.mvu_vars_position ?? 'user_tail') as 'system' | 'user_tail';
    reflectPrompt.value = s.reflect_prompt ?? '';
    // 单独恢复角色模板时，旧服务可能只回填被修改的字段。
    if (!partial || s.preset_tail_prompt !== undefined) presetTailPrompt.value = s.preset_tail_prompt ?? '';
    if (!partial || s.preset_tail_role !== undefined) presetTailRole.value = s.preset_tail_role === 'assistant' ? 'assistant' : 'user';
    if (!partial || s.reflect_advice_prompt !== undefined) reflectAdvicePrompt.value = s.reflect_advice_prompt ?? '';
    if (!partial || s.reflect_advice_role !== undefined) reflectAdviceRole.value = s.reflect_advice_role === 'assistant' ? 'assistant' : 'user';
    literaryBundleEnabled.value = s.literary_bundle_enabled ?? false;
    literaryStylePreset.value = s.literary_style_preset ?? '';
    literaryRecommendPreset.value = s.literary_recommend_preset ?? '';
    // 全局默认变更经回调桥通知 uiPrefs(其内部写 defaultRenderHtml 并按卡记忆重算生效值)
    if (!partial || s.render_html !== undefined) notifyRenderHtmlDefault(s.render_html ?? false);
    compactionMode.value = (s.compaction_mode as 'off' | 'manual' | 'auto') ?? 'off';
    compactionThreshold.value = s.compaction_threshold ?? 0.8;
    compactionKeepRecent.value = s.compaction_keep_recent ?? 4;
    compactionSnipBytes.value = s.compaction_snip_bytes ?? 8192;
    memoryDistillEnabled.value = s.memory_distill_enabled ?? false;
    memoryInjectLimit.value = s.memory_inject_limit ?? 8;
    memoryInjectCharBudget.value = s.memory_inject_char_budget ?? 2000;
    memoryMaxEntries.value = s.memory_max_entries ?? 200;
    // 剧情推演词条同步两档(RPFLOW-2):默认均关闭，避免后台归档自动改写角色卡内嵌世界书造成跨会话串台
    worldbookSyncCharacterEnabled.value = s.worldbook_sync_character_enabled ?? false;
    worldbookSyncGlobalEnabled.value = s.worldbook_sync_global_enabled ?? false;
    undoEnabled.value = s.undo_enabled ?? true;
  }

  // 读请求可能在后续保存完成后才返回。新读取和已确认的写入均会使较早的读取失效。
  let readRevision = 0;
  async function loadSettings(): Promise<void> {
    const revision = ++readRevision;
    settingsError.value = '';
    try {
      const s = await api.getSettings();
      if (revision !== readRevision) return;
      applyRuntimeSettings(s);
      const modelConn = useModelConnStore();
      if (!modelConn.model && s.model) modelConn.model = s.model;
    } catch (e) {
      if (revision !== readRevision) return;
      settingsError.value = `设置加载失败，${(e as Error).message}`;
    }
  }

  // 连接、参数与 HTML 开关共用这一条写入队列。失败只回传给本次调用者。
  let saveQueue: Promise<void> = Promise.resolve();
  const injectionFields = [
    'preset_tail_prompt', 'preset_tail_role', 'reflect_advice_prompt', 'reflect_advice_role',
  ] as const;
  function saveSettingsAndRead(patch: api.RuntimeSettingsPatch): Promise<api.RuntimeSettings> {
    const queued = saveQueue.then(async () => {
      const res = await api.saveSettings(patch);
      const s = res?.settings;
      if (res?.ok !== true || !s || typeof s !== 'object' || Array.isArray(s)) {
        throw new Error('服务未确认设置已保存，请检查连接后重试。');
      }
      if (injectionFields.some(key => patch[key] !== undefined && patch[key] !== s[key])) {
        throw new Error('服务未确认预设尾部或反思建议已保存，请重试。');
      }
      ++readRevision;
      settingsError.value = '';
      if (typeof s.model === 'string') useModelConnStore().model = s.model;
      applyRuntimeSettings(s, true);
      return s;
    });
    saveQueue = queued.then(() => undefined, () => undefined);
    return queued;
  }

  async function saveSettings(patch: api.RuntimeSettingsPatch): Promise<void> {
    await saveSettingsAndRead(patch);
  }

  const queueSettingsSave = saveSettings;
  registerSettingsSaver(queueSettingsSave);

  // 预设导入与切换也能带回生效配置，先发的读取不得覆盖新的回执。
  let promptRevision = 0;
  function applyPromptInjectConfig(config: api.PromptInjectConfig): void {
    ++promptRevision;
    promptInject.value = config;
  }

  async function loadPromptInject(): Promise<void> {
    const revision = ++promptRevision;
    try {
      const loaded = await api.getPromptInject();
      if (revision === promptRevision) promptInject.value = loaded;
    } catch (e) {
      console.error('读取预设配置失败', e);
    }
  }

  async function activateDefaultPreset() {
    const result = await api.activateDefaultPreset();
    applyPromptInjectConfig(result.config);
    return result.presets;
  }

  return {
    temperature,
    topP,
    maxTokens,
    maxContextTokens,
    maxToolRounds,
    toolHistoryKeepRounds,
    toolHistoryBudgetTokens,
    sessionTokenBudget,
    sessionBudgetAction,
    loopGuardSemanticWindow,
    loopGuardSemanticMinCalls,
    loopGuardSemanticMaxDistinct,
    mvuModel,
    mvuTemperatureInput,
    compactionMode,
    compactionThreshold,
    compactionKeepRecent,
    compactionSnipBytes,
    memoryDistillEnabled,
    memoryInjectLimit,
    memoryInjectCharBudget,
    memoryMaxEntries,
    worldbookSyncCharacterEnabled,
    worldbookSyncGlobalEnabled,
    undoEnabled,
    agentSystemPrompt,
    settingsError,
    mvuVarsPosition,
    reflectPrompt,
    presetTailPrompt,
    presetTailRole,
    reflectAdvicePrompt,
    reflectAdviceRole,
    literaryBundleEnabled,
    literaryStylePreset,
    literaryRecommendPreset,
    promptInject,
    loadSettings,
    saveSettings,
    saveSettingsAndRead,
    queueSettingsSave,
    loadPromptInject,
    applyPromptInjectConfig,
    activateDefaultPreset,
  };
});
