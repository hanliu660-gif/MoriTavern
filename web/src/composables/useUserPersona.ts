// 用户设定(USERPERSONA-1 / Phase 2 多面具人设库与按角色绑定):角色扮演专属。
// 模块级 config 供显示层只读(ChatMessageItem / scriptRunner / ChatTopbar),draft 供设置区编辑;
// 保存走 API,不直写 Pinia store(check-arch 直写基线)。
import { computed, ref } from 'vue';
import * as api from '../api';
import type { UserPersonaItem } from '../api';

const DEFAULT_CONFIG: api.UserPersonaConfig = {
  enabled: false,
  name: '',
  description: '',
};

/** 已保存配置(显示层只读) */
const config = ref<api.UserPersonaConfig>(clone(DEFAULT_CONFIG));
/** 设置区草稿(保存时才提交) */
const draft = ref<api.UserPersonaConfig>(clone(DEFAULT_CONFIG));
const loading = ref(false);
const saving = ref(false);
const error = ref('');
let loaded = false;

function clone(c: api.UserPersonaConfig): api.UserPersonaConfig {
  const out: api.UserPersonaConfig = {
    enabled: c.enabled,
    name: c.name,
    description: c.description,
  };
  if (c.personas && c.personas.length > 0) {
    out.personas = c.personas.map((p) => ({
      id: p.id,
      name: p.name,
      description: p.description,
      visual_tags: p.visual_tags ?? '',
    }));
  }
  if (c.default_persona_id) {
    out.default_persona_id = c.default_persona_id;
  }
  if (c.character_bindings && Object.keys(c.character_bindings).length > 0) {
    out.character_bindings = { ...c.character_bindings };
  }
  return out;
}

/** 从服务端加载;失败时保留当前配置并记录错误(不抛,避免阻塞聊天) */
async function load(): Promise<boolean> {
  if (loading.value) return false;
  loading.value = true;
  error.value = '';
  try {
    const c = await api.getUserPersona();
    config.value = clone(c);
    draft.value = clone(c);
    loaded = true;
    return true;
  } catch (e) {
    error.value = `读取失败:${(e as Error).message}`;
    return false;
  } finally {
    loading.value = false;
  }
}

/** 启动/首次使用时的懒加载:失败静默回退默认,不阻塞聊天 */
async function ensureLoaded(): Promise<void> {
  if (loaded || loading.value) return;
  await load();
}

/** 保存草稿;成功后同步 config;失败保留 draft 并给出错误 */
async function save(): Promise<boolean> {
  if (saving.value) return false;
  saving.value = true;
  error.value = '';
  try {
    const c = await api.saveUserPersona(clone(draft.value));
    config.value = clone(c);
    draft.value = clone(c);
    loaded = true;
    return true;
  } catch (e) {
    error.value = `保存失败:${(e as Error).message}`;
    return false;
  } finally {
    saving.value = false;
  }
}

/** 快捷为指定角色绑定/解绑面具（同步更新 config 与 draft） */
async function bindCharacter(characterId: string, personaId: string | null): Promise<boolean> {
  if (!characterId || saving.value) return false;
  saving.value = true;
  error.value = '';
  try {
    const c = await api.setUserPersonaBinding(characterId, personaId);
    config.value = clone(c);
    draft.value = clone(c);
    loaded = true;
    return true;
  } catch (e) {
    error.value = `切换面具失败:${(e as Error).message}`;
    return false;
  } finally {
    saving.value = false;
  }
}

/** 清空草稿(仍需保存才落库) */
function resetDraft(): void {
  draft.value = clone(DEFAULT_CONFIG);
}

/** 按角色解析生效面具（优先角色专属绑定，其次全局默认，最后回退旧字段） */
function resolveForCharacter(characterId?: string | null): { id: string; name: string; description: string; visual_tags: string } {
  const cfg = config.value;
  const list = cfg.personas ?? [];
  const boundId = characterId ? cfg.character_bindings?.[characterId] : undefined;
  const hit =
    (boundId ? list.find((p) => p.id === boundId) : undefined) ??
    list.find((p) => p.id === cfg.default_persona_id) ??
    list[0];
  if (hit) {
    return {
      id: hit.id,
      name: hit.name,
      description: hit.description,
      visual_tags: hit.visual_tags ?? '',
    };
  }
  return { id: '', name: cfg.name, description: cfg.description, visual_tags: '' };
}

function userNameFor(characterId?: string | null): string {
  if (!config.value.enabled) return '用户';
  const name = resolveForCharacter(characterId).name.trim();
  return name || '用户';
}

const personas = computed(() => config.value.personas ?? []);

const userName = computed(() =>
  config.value.enabled && config.value.name.trim() ? config.value.name.trim() : '用户',
);
const userDescription = computed(() =>
  config.value.enabled ? config.value.description : '',
);

export function useUserPersona() {
  return {
    config,
    draft,
    personas,
    loading,
    saving,
    error,
    userName,
    userDescription,
    resolveForCharacter,
    userNameFor,
    load,
    ensureLoaded,
    save,
    bindCharacter,
    resetDraft,
  };
}
