// tavernRuntimeTypes.ts — L1 统一 SillyTavern / JS-Slash-Runner v4.13.0 运行时契约类型、事件常量与世界书 V3 映射纯函数。
// 供 L1(utils/api)、L2(composables/stores)、L3(sandbox/th-runtime/components/cardScriptHost) 共享，无上层依赖。

export type VariableScope =
  | 'global'
  | 'preset'
  | 'character'
  | 'chat'
  | 'message'
  | 'script'
  | 'extension';

export type VariableOption =
  | { type: 'global' | 'preset' | 'character' | 'chat' }
  | { type: 'message'; message_id?: number | 'latest' }
  | { type: 'script'; script_id?: string }
  | { type: 'extension'; extension_id: string };

export interface HelperChatMessage {
  message_id: number;
  name: string;
  role: 'system' | 'assistant' | 'user';
  is_hidden: boolean;
  message: string;
  data: Record<string, unknown>;
  extra: Record<string, unknown>;
  swipe_id?: number;
  swipes?: string[];
  swipes_data?: Record<string, unknown>[];
}

export interface HelperChatMessageSwiped {
  message_id: number;
  name: string;
  role: 'system' | 'assistant' | 'user';
  is_hidden: boolean;
  swipe_id: number;
  swipes: string[];
  swipes_data: Record<string, unknown>[];
  swipes_info: Record<string, unknown>[];
}

export interface SnapshotChatMessage {
  id?: string | number;
  message_id: number;
  name: string;
  role: 'system' | 'assistant' | 'user';
  is_hidden: boolean;
  message: string;
  data: Record<string, unknown>;
  extra: Record<string, unknown>;
  swipe_id: number;
  swipes: string[];
  swipes_data: Record<string, unknown>[];
  swipes_info: Record<string, unknown>[];
}

export type V3WorldbookStrategyType = 'constant' | 'selective' | 'vectorized';
export type V3WorldbookSecondaryLogic = 'and_any' | 'and_all' | 'not_all' | 'not_any';
export type V3WorldbookPositionType =
  | 'before_character_definition'
  | 'after_character_definition'
  | 'before_example_messages'
  | 'after_example_messages'
  | 'before_author_note'
  | 'after_author_note'
  | 'at_depth'
  | 'outlet';

export interface V3WorldbookEntry {
  uid: number;
  name: string;
  enabled: boolean;
  strategy: {
    type: V3WorldbookStrategyType;
    keys: (string | RegExp)[];
    keys_secondary: {
      logic: V3WorldbookSecondaryLogic;
      keys: (string | RegExp)[];
    };
    scan_depth: 'same_as_global' | number;
  };
  position: {
    type: V3WorldbookPositionType;
    role: 'system' | 'assistant' | 'user';
    depth: number;
    order: number;
  };
  content: string;
  probability: number;
  recursion: {
    prevent_incoming: boolean;
    prevent_outgoing: boolean;
    delay_until: number | null;
  };
  effect: {
    sticky: number | null;
    cooldown: number | null;
    delay: number | null;
  };
  extra?: Record<string, unknown>;
}

export interface CharWorldbooks {
  primary: string | null;
  additional: string[];
}

export type TavernRegexScope = 'global' | 'preset' | 'character';

export interface TavernRegex {
  id: string;
  script_name: string;
  enabled: boolean;
  find_regex: string;
  trim_strings: string[];
  replace_string: string;
  source: {
    user_input: boolean;
    ai_output: boolean;
    slash_command: boolean;
    world_info: boolean;
    reasoning: boolean;
  };
  destination: {
    display: boolean;
    prompt: boolean;
  };
  run_on_edit: boolean;
  min_depth: number | null;
  max_depth: number | null;
  scope?: TavernRegexScope;
}

export interface InjectedPromptWire {
  id: string;
  content: string;
  role?: string;
  position?: string;
  depth?: number;
  order?: number;
  should_scan?: boolean;
}

export interface TavernPresetSnapshot {
  libraryId?: string;
  prompt_order?: Array<{ identifier: string; enabled: boolean }>;
  name: string;
  settings: Record<string, unknown>;
  prompts: Array<Record<string, unknown>>;
  prompts_unused?: Array<Record<string, unknown>>;
  extensions?: Record<string, unknown>;
}

export interface TavernAudioSnapshot {
  list: { bgm: Array<{ title: string; url: string }>; ambient: Array<{ title: string; url: string }> };
  settings: {
    bgm: { enabled: boolean; mode: string; muted: boolean; volume: number };
    ambient: { enabled: boolean; mode: string; muted: boolean; volume: number };
  };
  current: {
    bgm: { src: string; title: string; playing: boolean; progress: number };
    ambient: { src: string; title: string; playing: boolean; progress: number };
  };
}

export interface TavernRuntimeSnapshot {
  version: string;
  sessionId: string | null;
  characterId: string;
  characterName: string;
  charAvatarPath: string;
  userName: string;
  userAvatarPath: string;
  generating: boolean;
  currentMessageId: number;
  lastMessageId: number;
  iframeName: string;
  scriptId: string;
  messages: SnapshotChatMessage[];
  variables: {
    global: Record<string, unknown>;
    preset: Record<string, unknown>;
    character: Record<string, unknown>;
    chat: Record<string, unknown>;
    script: Record<string, Record<string, unknown>>;
    extension: Record<string, Record<string, unknown>>;
  };
  mvu: {
    stat_data: Record<string, unknown>;
    display_data: Record<string, unknown>;
    delta_data?: Record<string, unknown>;
    schema?: Record<string, unknown>;
    initialized_lorebooks?: Record<string, unknown[]>;
    /** 为 true 时表示宿主已完成 unwrapStatTree，帧内无需二次解包（防双元素数组被误拆） */
    mvuUnwrapped?: boolean;
  };
  worldbooks: {
    all: string[];
    global: string[];
    char: CharWorldbooks;
    chat: string | null;
  };
  sharedGlobals?: Record<string, unknown>;
  charData?: Record<string, unknown> | null;
  characters?: Array<Record<string, unknown>>;
  chatMetadata?: Record<string, unknown>;
  presetName?: string;
  presetNames?: string[];
  presets?: Record<string, TavernPresetSnapshot>;
  modelName?: string;
  regexes?: TavernRegex[];
  characterRegexEnabled?: boolean;
  audio?: TavernAudioSnapshot;
}

export interface TavernRuntimeDelta {
  sessionId?: string | null;
  characterId?: string;
  characterName?: string;
  charAvatarPath?: string;
  userName?: string;
  userAvatarPath?: string;
  generating?: boolean;
  currentMessageId?: number;
  lastMessageId?: number;
  messages?: SnapshotChatMessage[];
  variables?: Partial<TavernRuntimeSnapshot['variables']>;
  mvu?: {
    stat_data: Record<string, unknown>;
    display_data: Record<string, unknown>;
    delta_data?: Record<string, unknown>;
    schema?: Record<string, unknown>;
    initialized_lorebooks?: Record<string, unknown[]>;
    mvuUnwrapped?: boolean;
  };
  worldbooks?: Partial<TavernRuntimeSnapshot['worldbooks']>;
  chatMetadata?: Record<string, unknown>;
  presetName?: string;
  presetNames?: string[];
  presets?: Record<string, TavernPresetSnapshot>;
  modelName?: string;
  regexes?: TavernRegex[];
  characterRegexEnabled?: boolean;
  audio?: TavernAudioSnapshot;
}

export interface SlashExecResult {
  ok: boolean;
  pipe: string;
  outputs: string[];
  events?: Array<{ name: string; args: unknown[] }>;
  variables_changed?: boolean;
  session_vars?: Record<string, unknown>;
  global_vars?: Record<string, unknown>;
  error?: string;
}

/** Exact 9 iframe_events from js-slash-runner v4.13.0 (src/function/event.ts:171-181) */
export const IFRAME_EVENTS = Object.freeze({
  MESSAGE_IFRAME_RENDER_STARTED: 'message_iframe_render_started',
  MESSAGE_IFRAME_RENDER_ENDED: 'message_iframe_render_ended',
  GENERATION_REQUESTED: 'js_generation_requested',
  GENERATION_STARTED: 'js_generation_started',
  STREAM_TOKEN_RECEIVED_FULLY: 'js_stream_token_received_fully',
  STREAM_TOKEN_RECEIVED_INCREMENTALLY: 'js_stream_token_received_incrementally',
  REASONING_TOKEN_RECEIVED_FULLY: 'js_reasoning_token_received_fully',
  REASONING_TOKEN_RECEIVED_INCREMENTALLY: 'js_reasoning_token_received_incrementally',
  GENERATION_ENDED: 'js_generation_ended',
} as const);

/** Exact 82 tavern_events copied verbatim from js-slash-runner v4.13.0 (src/function/event.ts:185-268) */
export const TAVERN_EVENTS = Object.freeze({
  APP_READY: 'app_ready',
  EXTRAS_CONNECTED: 'extras_connected',
  MESSAGE_SWIPED: 'message_swiped',
  MESSAGE_SENT: 'message_sent',
  MESSAGE_RECEIVED: 'message_received',
  MESSAGE_EDITED: 'message_edited',
  MESSAGE_DELETED: 'message_deleted',
  MESSAGE_UPDATED: 'message_updated',
  MESSAGE_FILE_EMBEDDED: 'message_file_embedded',
  MESSAGE_REASONING_EDITED: 'message_reasoning_edited',
  MESSAGE_REASONING_DELETED: 'message_reasoning_deleted',
  MESSAGE_SWIPE_DELETED: 'message_swipe_deleted',
  MORE_MESSAGES_LOADED: 'more_messages_loaded',
  IMPERSONATE_READY: 'impersonate_ready',
  CHAT_CHANGED: 'chat_id_changed',
  GENERATION_AFTER_COMMANDS: 'GENERATION_AFTER_COMMANDS',
  GENERATION_STARTED: 'generation_started',
  GENERATION_STOPPED: 'generation_stopped',
  GENERATION_ENDED: 'generation_ended',
  SD_PROMPT_PROCESSING: 'sd_prompt_processing',
  EXTENSIONS_FIRST_LOAD: 'extensions_first_load',
  EXTENSION_SETTINGS_LOADED: 'extension_settings_loaded',
  SETTINGS_LOADED: 'settings_loaded',
  SETTINGS_UPDATED: 'settings_updated',
  MOVABLE_PANELS_RESET: 'movable_panels_reset',
  SETTINGS_LOADED_BEFORE: 'settings_loaded_before',
  SETTINGS_LOADED_AFTER: 'settings_loaded_after',
  CHATCOMPLETION_SOURCE_CHANGED: 'chatcompletion_source_changed',
  CHATCOMPLETION_MODEL_CHANGED: 'chatcompletion_model_changed',
  OAI_PRESET_CHANGED_BEFORE: 'oai_preset_changed_before',
  OAI_PRESET_CHANGED_AFTER: 'oai_preset_changed_after',
  OAI_PRESET_EXPORT_READY: 'oai_preset_export_ready',
  OAI_PRESET_IMPORT_READY: 'oai_preset_import_ready',
  WORLDINFO_SETTINGS_UPDATED: 'worldinfo_settings_updated',
  WORLDINFO_UPDATED: 'worldinfo_updated',
  CHARACTER_EDITOR_OPENED: 'character_editor_opened',
  CHARACTER_EDITED: 'character_edited',
  CHARACTER_PAGE_LOADED: 'character_page_loaded',
  USER_MESSAGE_RENDERED: 'user_message_rendered',
  CHARACTER_MESSAGE_RENDERED: 'character_message_rendered',
  FORCE_SET_BACKGROUND: 'force_set_background',
  CHAT_DELETED: 'chat_deleted',
  CHAT_CREATED: 'chat_created',
  GENERATE_BEFORE_COMBINE_PROMPTS: 'generate_before_combine_prompts',
  GENERATE_AFTER_COMBINE_PROMPTS: 'generate_after_combine_prompts',
  GENERATE_AFTER_DATA: 'generate_after_data',
  WORLD_INFO_ACTIVATED: 'world_info_activated',
  TEXT_COMPLETION_SETTINGS_READY: 'text_completion_settings_ready',
  CHAT_COMPLETION_SETTINGS_READY: 'chat_completion_settings_ready',
  CHAT_COMPLETION_PROMPT_READY: 'chat_completion_prompt_ready',
  CHARACTER_FIRST_MESSAGE_SELECTED: 'character_first_message_selected',
  CHARACTER_DELETED: 'characterDeleted',
  CHARACTER_DUPLICATED: 'character_duplicated',
  CHARACTER_RENAMED: 'character_renamed',
  CHARACTER_RENAMED_IN_PAST_CHAT: 'character_renamed_in_past_chat',
  SMOOTH_STREAM_TOKEN_RECEIVED: 'stream_token_received',
  STREAM_TOKEN_RECEIVED: 'stream_token_received',
  STREAM_REASONING_DONE: 'stream_reasoning_done',
  FILE_ATTACHMENT_DELETED: 'file_attachment_deleted',
  WORLDINFO_FORCE_ACTIVATE: 'worldinfo_force_activate',
  OPEN_CHARACTER_LIBRARY: 'open_character_library',
  ONLINE_STATUS_CHANGED: 'online_status_changed',
  IMAGE_SWIPED: 'image_swiped',
  CONNECTION_PROFILE_LOADED: 'connection_profile_loaded',
  CONNECTION_PROFILE_CREATED: 'connection_profile_created',
  CONNECTION_PROFILE_DELETED: 'connection_profile_deleted',
  CONNECTION_PROFILE_UPDATED: 'connection_profile_updated',
  TOOL_CALLS_PERFORMED: 'tool_calls_performed',
  TOOL_CALLS_RENDERED: 'tool_calls_rendered',
  CHARACTER_MANAGEMENT_DROPDOWN: 'charManagementDropdown',
  SECRET_WRITTEN: 'secret_written',
  SECRET_DELETED: 'secret_deleted',
  SECRET_ROTATED: 'secret_rotated',
  SECRET_EDITED: 'secret_edited',
  PRESET_CHANGED: 'preset_changed',
  PRESET_DELETED: 'preset_deleted',
  PRESET_RENAMED: 'preset_renamed',
  PRESET_RENAMED_BEFORE: 'preset_renamed_before',
  MAIN_API_CHANGED: 'main_api_changed',
  WORLDINFO_ENTRIES_LOADED: 'worldinfo_entries_loaded',
  WORLDINFO_SCAN_DONE: 'worldinfo_scan_done',
  MEDIA_ATTACHMENT_DELETED: 'media_attachment_deleted',
} as const);

const POS_NUM_TO_TYPE: Record<number, V3WorldbookPositionType> = {
  0: 'before_character_definition',
  1: 'after_character_definition',
  2: 'before_author_note',
  3: 'after_author_note',
  4: 'at_depth',
  5: 'before_example_messages',
  6: 'after_example_messages',
  7: 'outlet',
};

const POS_TYPE_TO_NUM: Record<V3WorldbookPositionType, number> = {
  before_character_definition: 0,
  after_character_definition: 1,
  before_author_note: 2,
  after_author_note: 3,
  at_depth: 4,
  before_example_messages: 5,
  after_example_messages: 6,
  outlet: 7,
};

const LOGIC_NUM_TO_STR: Record<number, V3WorldbookSecondaryLogic> = {
  0: 'and_any',
  1: 'not_all',
  2: 'not_any',
  3: 'and_all',
};

const ROLE_NUM_TO_STR: Record<number, 'system' | 'user' | 'assistant'> = {
  0: 'system',
  1: 'user',
  2: 'assistant',
};

/** 将 MoriTavern / SillyTavern 原始世界书条目归一化为 JSR v4.13.0 V3 WorldbookEntry */
export function toV3WorldbookEntry(raw: Record<string, unknown>, fallbackUid = 0): V3WorldbookEntry {
  const uid = Number.isInteger(Number(raw.uid))
    ? Number(raw.uid)
    : Number.isInteger(Number(raw.id))
      ? Number(raw.id)
      : fallbackUid;
  const name =
    typeof raw.name === 'string' && raw.name
      ? raw.name
      : typeof raw.comment === 'string'
        ? raw.comment
        : '';
  const enabled = typeof raw.enabled === 'boolean' ? raw.enabled : raw.disable !== true;

  const rawStrat = raw.strategy && typeof raw.strategy === 'object' ? (raw.strategy as Record<string, unknown>) : null;
  const rawKeys = Array.isArray(rawStrat?.keys)
    ? rawStrat.keys
    : Array.isArray(raw.keys)
      ? raw.keys
      : Array.isArray(raw.key)
        ? raw.key
        : [];
  const rawSecObj =
    rawStrat?.keys_secondary && typeof rawStrat.keys_secondary === 'object'
      ? (rawStrat.keys_secondary as Record<string, unknown>)
      : null;
  const rawSecKeys = Array.isArray(rawSecObj?.keys)
    ? rawSecObj.keys
    : Array.isArray(raw.keys_secondary)
      ? raw.keys_secondary
      : Array.isArray(raw.keysecondary)
        ? raw.keysecondary
        : [];
  const logicRaw = rawSecObj?.logic;
  const logic: V3WorldbookSecondaryLogic =
    logicRaw === 'and_any' || logicRaw === 'and_all' || logicRaw === 'not_all' || logicRaw === 'not_any'
      ? logicRaw
      : (LOGIC_NUM_TO_STR[Number(raw.selectiveLogic ?? 0)] ?? 'and_any');
  const stratType: V3WorldbookStrategyType =
    rawStrat?.type === 'constant' || rawStrat?.type === 'selective' || rawStrat?.type === 'vectorized'
      ? rawStrat.type
      : raw.constant === true
        ? 'constant'
        : raw.vectorized === true
          ? 'vectorized'
          : 'selective';
  const scanDepthRaw = rawStrat?.scan_depth ?? raw.scanDepth ?? raw.scan_depth;
  const scanDepth: 'same_as_global' | number =
    typeof scanDepthRaw === 'number' && Number.isFinite(scanDepthRaw) ? scanDepthRaw : 'same_as_global';

  const rawPos = raw.position && typeof raw.position === 'object' ? (raw.position as Record<string, unknown>) : null;
  const posType: V3WorldbookPositionType =
    rawPos && typeof rawPos.type === 'string' && rawPos.type in POS_TYPE_TO_NUM
      ? (rawPos.type as V3WorldbookPositionType)
      : (POS_NUM_TO_TYPE[Number(raw.position ?? 0)] ?? 'before_character_definition');
  const posRoleRaw = rawPos?.role ?? raw.role;
  const posRole: 'system' | 'assistant' | 'user' =
    posRoleRaw === 'system' || posRoleRaw === 'user' || posRoleRaw === 'assistant'
      ? posRoleRaw
      : (ROLE_NUM_TO_STR[Number(posRoleRaw ?? 0)] ?? 'system');
  const depth = Number.isFinite(Number(rawPos?.depth ?? raw.depth)) ? Number(rawPos?.depth ?? raw.depth) : 4;
  const order = Number.isFinite(Number(rawPos?.order ?? raw.order)) ? Number(rawPos?.order ?? raw.order) : 100;

  const rawRec = raw.recursion && typeof raw.recursion === 'object' ? (raw.recursion as Record<string, unknown>) : null;
  const rawEff = raw.effect && typeof raw.effect === 'object' ? (raw.effect as Record<string, unknown>) : null;
  const numOrNull = (v: unknown): number | null => (typeof v === 'number' && v > 0 ? v : null);

  const out: V3WorldbookEntry = {
    uid,
    name,
    enabled,
    strategy: {
      type: stratType,
      keys: rawKeys.map((k) => (k instanceof RegExp ? k : String(k))),
      keys_secondary: {
        logic,
        keys: rawSecKeys.map((k) => (k instanceof RegExp ? k : String(k))),
      },
      scan_depth: scanDepth,
    },
    position: {
      type: posType,
      role: posRole,
      depth,
      order,
    },
    content: typeof raw.content === 'string' ? raw.content : '',
    probability:
      raw.useProbability === false
        ? 100
        : typeof raw.probability === 'number' && Number.isFinite(raw.probability)
          ? raw.probability
          : 100,
    recursion: {
      prevent_incoming: Boolean(rawRec?.prevent_incoming ?? raw.excludeRecursion ?? false),
      prevent_outgoing: Boolean(rawRec?.prevent_outgoing ?? raw.preventRecursion ?? false),
      delay_until: numOrNull(rawRec?.delay_until ?? raw.delayUntilRecursion),
    },
    effect: {
      sticky: numOrNull(rawEff?.sticky ?? raw.sticky),
      cooldown: numOrNull(rawEff?.cooldown ?? raw.cooldown),
      delay: numOrNull(rawEff?.delay ?? raw.delay),
    },
  };
  if (raw.extra && typeof raw.extra === 'object' && !Array.isArray(raw.extra)) {
    out.extra = raw.extra as Record<string, unknown>;
  }
  return out;
}

/** 将 V3 WorldbookEntry 或 V2 补丁还原为后端 WorldBookEntry 可持久化字段 */
export function fromV3OrV2WorldbookPatch(raw: Record<string, unknown>): {
  uid?: number;
  comment?: string;
  content?: string;
  keys?: string[];
  keys_secondary?: string[];
  enabled?: boolean;
  constant?: boolean;
  position?: number;
  depth?: number;
  order?: number;
  probability?: number | null;
} {
  const out: {
    uid?: number;
    comment?: string;
    content?: string;
    keys?: string[];
    keys_secondary?: string[];
    enabled?: boolean;
    constant?: boolean;
    position?: number;
    depth?: number;
    order?: number;
    probability?: number | null;
  } = {};
  const uid = Number(raw.uid ?? raw.id);
  if (Number.isInteger(uid)) out.uid = uid;
  if (typeof raw.enabled === 'boolean') out.enabled = raw.enabled;
  else if (typeof raw.disable === 'boolean') out.enabled = !raw.disable;
  if (typeof raw.name === 'string') out.comment = raw.name;
  else if (typeof raw.comment === 'string') out.comment = raw.comment;
  if (typeof raw.content === 'string') out.content = raw.content;

  const strat = raw.strategy && typeof raw.strategy === 'object' ? (raw.strategy as Record<string, unknown>) : null;
  if (strat) {
    if (typeof strat.type === 'string') out.constant = strat.type === 'constant';
    if (Array.isArray(strat.keys)) out.keys = strat.keys.map((k) => String(k));
    const sec = strat.keys_secondary && typeof strat.keys_secondary === 'object'
      ? (strat.keys_secondary as Record<string, unknown>)
      : null;
    if (Array.isArray(sec?.keys)) out.keys_secondary = sec.keys.map((k) => String(k));
  } else {
    if (typeof raw.constant === 'boolean') out.constant = raw.constant;
    const rawKeys = Array.isArray(raw.keys) ? raw.keys : Array.isArray(raw.key) ? raw.key : null;
    if (rawKeys) out.keys = rawKeys.map((k) => String(k));
    const rawSec = Array.isArray(raw.keys_secondary)
      ? raw.keys_secondary
      : Array.isArray(raw.keysecondary)
        ? raw.keysecondary
        : null;
    if (rawSec) out.keys_secondary = rawSec.map((k) => String(k));
  }

  const pos = raw.position && typeof raw.position === 'object' ? (raw.position as Record<string, unknown>) : null;
  if (pos) {
    if (typeof pos.type === 'string' && pos.type in POS_TYPE_TO_NUM) {
      out.position = POS_TYPE_TO_NUM[pos.type as V3WorldbookPositionType];
    }
    if (typeof pos.depth === 'number' && Number.isInteger(pos.depth)) out.depth = pos.depth;
    if (typeof pos.order === 'number' && Number.isInteger(pos.order)) out.order = pos.order;
  } else {
    if (typeof raw.position === 'number' && Number.isInteger(raw.position)) out.position = raw.position;
    if (typeof raw.depth === 'number' && Number.isInteger(raw.depth)) out.depth = raw.depth;
    if (typeof raw.order === 'number' && Number.isInteger(raw.order)) out.order = raw.order;
  }
  if (typeof raw.probability === 'number' && Number.isFinite(raw.probability)) {
    out.probability = raw.probability;
  }
  return out;
}
