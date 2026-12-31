// Mori Plugin API v1. This expression runs once per event in the isolated QuickJS VM.
// No host operations are exposed here. The server validates the result again before
// writing private storage. Any other effect remains a proposal for the UI.
(input, install) => {
  'use strict';
  const { manifest, event, context, preview } = input;
  const { parse, stringify } = JSON;
  const own = (obj, name) => Object.prototype.hasOwnProperty.call(obj, name);
  const copy = value => value === undefined ? undefined : parse(stringify(value));
  const now = Date.now.bind(Date);
  const start = now();
  const view = { panels: [], buttons: [], shortcuts: [] };
  const actions = [], logs = [];
  const storage = Object.assign(Object.create(null), input.storage);
  const grants = new Set(manifest.permissions);
  const listeners = new Map();
  const external = ['message', 'session', 'character', 'theme'];
  const supported = [...external, 'start', 'stop', 'action', 'settings', 'result', 'modelResult', 'mediaResult'];
  let hasProposal = false;
  let count = 0;

  function check(valid, code = 'INVALID') {
    if (valid) return;
    const error = new Error({
      PERMISSION: '清单未声明所需能力',
      INVALID: '接口参数不符合约定',
      LIMIT: '超出插件用量限制',
      CONTEXT: '请在点击插件控件时发起操作',
      ASYNC: '插件入口和回调只支持同步执行',
      UNSUPPORTED: '不支持此事件',
    }[code]);
    error.code = code;
    throw error;
  }
  function permit(cap) {
    check(grants.has(cap), 'PERMISSION');
  }
  function text(value, max = 4096, empty = false) {
    check(typeof value === 'string' && !value.includes('\0') && (empty || value.trim()) &&
      value.length <= 2 * max && Array.from(value).length <= max);
    return value;
  }
  function label(value, max) {
    text(value, max);
    check(!/[\x00-\x1f\x7f-\x9f]/.test(value));
    return value;
  }
  function key(value, max = 64) {
    check(typeof value === 'string' && value.length <= max && /^[a-zA-Z][a-zA-Z0-9_.-]*$/.test(value)
      && value !== 'constructor' && value !== 'prototype');
    return value;
  }
  function fields(obj, allowed) {
    check(obj && typeof obj === 'object' && !Array.isArray(obj) &&
      Object.keys(obj).every(k => allowed.includes(k)));
  }
  function bytes(value) {
    let size = 0;
    for (const ch of stringify(value)) {
      const n = ch.codePointAt(0);
      size += n < 128 ? 1 : n < 2048 ? 2 : n < 65536 ? 3 : 4;
    }
    return size;
  }
  // Reject lossy JSON values, holes, cycles and accessor properties.
  function plain(value, startDepth = 0) {
    const seen = new Set();
    let nodes = 0;
    function visit(v, depth) {
      check(depth <= 32 && ++nodes <= 32768, 'LIMIT');
      if (Number.isInteger(v)) check(Number.isSafeInteger(v));
      if (v === null || typeof v === 'boolean' || typeof v === 'string' || Number.isFinite(v)) return v;
      check(typeof v === 'object' && !seen.has(v));
      seen.add(v);
      const array = Array.isArray(v);
      check(Object.keys(v).length <= 8192);
      if (array) check(v.length <= 8192 && Object.keys(v).length === v.length);
      else check([null, Object.prototype].includes(Object.getPrototypeOf(v)));
      const obj = array ? [] : Object.create(null);
      for (const k of Object.keys(v)) {
        check(!['constructor', '__proto__', 'prototype'].includes(k) && !k.includes('\0'));
        const d = Object.getOwnPropertyDescriptor(v, k);
        check(own(d, 'value') && (!array || String(obj.length) === k));
        obj[k] = visit(d.value, depth + 1);
      }
      seen.delete(v);
      return obj;
    }
    const result = visit(value, startDepth);
    check(bytes(result) <= 65536, 'LIMIT');
    return result;
  }
  function asset(path) {
    check(typeof path === 'string' && manifest.assets.includes(path) &&
      /^assets\/.+\.(png|jpe?g|webp)$/i.test(path));
    return path;
  }
  function button(spec) {
    fields(spec, ['id', 'label']);
    return { id: key(spec.id), label: label(spec.label, 80) };
  }
  function panel(spec) {
    fields(spec, ['id', 'title', 'text', 'image', 'buttons']);
    const item = { id: key(spec.id), title: label(spec.title, 120), text: text(spec.text, 4096, true) };
    if (spec.image !== undefined) item.image = asset(spec.image);
    if (spec.buttons !== undefined) {
      check(Array.isArray(spec.buttons));
      check(spec.buttons.length <= 8, 'LIMIT');
      item.buttons = spec.buttons.map(button);
      check(new Set(item.buttons.map(b => b.id)).size === item.buttons.length);
    }
    return item;
  }
  function declare(list, spec, read) {
    permit('ui');
    const item = read(spec);
    const index = list.findIndex(x => x.id === item.id);
    if (index === -1) {
      check(list.length < 8, 'LIMIT');
      list.push(item);
    } else list[index] = item;
  }
  function palette(spec) {
    const colors = ['background', 'surface', 'text', 'accent', 'button', 'buttonText'];
    fields(spec, [...colors, 'image', 'decoration']);
    const item = {};
    for (const k of colors) {
      const value = spec[k];
      check(typeof value === 'string' && /^#[0-9a-f]{6}$/i.test(value));
      item[k] = value;
    }
    for (const k of ['image', 'decoration']) if (spec[k] !== undefined) item[k] = asset(spec[k]);
    return item;
  }
  function add(action) {
    check(actions.length < 8, 'LIMIT');
    actions.push(action);
  }
  function propose(cap, type, args) {
    permit(cap);
    check(event.type === 'action', 'CONTEXT');
    check(!hasProposal, 'LIMIT');
    add({ type, ...args() });
    hasProposal = true;
  }
  function register(name, fn) {
    check(supported.includes(name), 'UNSUPPORTED');
    if (external.includes(name)) permit('events');
    if (name === 'modelResult') permit('model');
    if (name === 'mediaResult') permit('media');
    check(typeof fn === 'function');
    check(++count <= 128, 'LIMIT');
    const list = listeners.get(name) || new Set();
    const entry = { fn };
    list.add(entry);
    listeners.set(name, list);
    return () => { list.delete(entry); };
  }
  function read(cap, data, fallback) {
    permit(cap);
    return copy(data ?? fallback);
  }
  function query(cap, rows, term = '') {
    permit(cap);
    const pattern = text(term, 4096, true).toLowerCase();
    return copy((rows || []).filter(row => !pattern || row.content.toLowerCase().includes(pattern) ||
      row.title?.toLowerCase().includes(pattern)));
  }
  function getData(prefix, k) {
    permit('storage');
    return copy(storage[prefix + key(k, 62)]);
  }
  function setData(prefix, k, value) {
    permit('storage');
    const id = prefix + key(k, 62);
    const data = plain(value, 1);
    check((own(storage, id) || Object.keys(storage).length < 128) &&
      bytes({ ...storage, [id]: data }) <= 65536, 'LIMIT');
    storage[id] = data;
  }
  function log(level, content) {
    permit('debug');
    check(logs.length < 32, 'LIMIT');
    logs.push({ level, text: text(content, 512, true) });
  }
  const mori = {
    plugin: {
      id: manifest.id, version: manifest.version, hostVersion: input.hostVersion, preview,
      status: preview ? 'preview' : event.type === 'stop' ? 'stopping' : 'running',
      onStart(fn) { register('start', fn); },
      onStop(fn) { register('stop', fn); },
      uninstall() { propose('ui', 'plugin.uninstall', () => ({})); },
    },
    ui: {
      panel(spec) { declare(view.panels, spec, panel); },
      button(spec) { declare(view.buttons, spec, button); },
      shortcut(spec) { declare(view.shortcuts, spec, button); },
      dialog(spec) { permit('ui'); add({ type: 'ui.dialog', panel: panel(spec) }); },
      toast(value) { permit('ui'); add({ type: 'ui.toast', text: text(value) }); },
    },
    theme: {
      current() { return Object.freeze(copy(context.appearance)); },
      apply(spec) {
        permit('theme');
        check(manifest.types.includes('theme'));
        fields(spec, ['font', 'radius', 'light', 'dark']);
        check(['system', 'serif', 'sans-serif', 'monospace'].includes(spec.font));
        const theme = { font: spec.font, light: palette(spec.light), dark: palette(spec.dark) };
        if (spec.radius !== undefined) {
          check(Number.isInteger(spec.radius) && spec.radius >= 0 && spec.radius <= 32);
          theme.radius = spec.radius;
        }
        view.theme = theme;
      },
    },
    chat: {
      current() { return read('chat.read', context.session, null); },
      messages(limit = 24) {
        permit('chat.read');
        check(Number.isInteger(limit) && limit >= 1 && limit <= 100);
        return copy((context.messages || []).slice(-limit));
      },
      setDraft(value) { propose('chat.draft', 'chat.draft', () => ({ text: text(value, 4096, true) })); },
      edit(id, value) {
        propose('chat.write', 'chat.edit', () => {
          check(Number.isSafeInteger(id) && id > 0);
          return { id, text: text(value) };
        });
      },
    },
    character: {
      current() { return read('character.read', context.character, null); },
      update(patch) {
        propose('character.write', 'character.update', () => {
          fields(patch, ['name', 'description', 'firstMes']);
          const result = {};
          for (const k of Object.keys(patch)) result[k] = k === 'name' ? label(patch[k], 80) : text(patch[k], 4096, true);
          check(Object.keys(result).length > 0);
          return { patch: result };
        });
      },
    },
    worldbook: {
      query(term) { return query('worldbook.read', context.entries, term); },
      update(id, value) { propose('worldbook.write', 'worldbook.update', () => ({ id: label(id, 256), text: text(value) })); },
    },
    memory: {
      query(term) { return query('memory.read', context.memories, term); },
      add(value) { propose('memory.write', 'memory.add', () => ({ text: text(value) })); },
      update(id, value) { propose('memory.write', 'memory.update', () => ({ id: label(id, 256), text: text(value) })); },
    },
    variables: {
      get(k) {
        permit('variables.read');
        return own(context.variables || {}, key(k)) ? copy(context.variables[k]) : undefined;
      },
      set(k, value) { propose('variables.write', 'variables.set', () => ({ key: key(k), value: plain(value) })); },
      getLocal(k) { return getData('v.', k); },
      setLocal(k, value) { setData('v.', k, value); },
    },
    model: {
      generate(prompt, maxTokens = 512) {
        propose('model', 'model.generate', () => {
          check(Number.isInteger(maxTokens) && maxTokens >= 1 && maxTokens <= 4096);
          return { prompt: text(prompt), maxTokens };
        });
      },
    },
    events: { on: register },
    storage: {
      get(k) { return getData('s.', k); },
      set(k, value) { setData('s.', k, value); },
      remove(k) { permit('storage'); delete storage['s.' + key(k, 62)]; },
      keys() { permit('storage'); return Object.keys(storage).filter(k => k.startsWith('s.')).map(k => k.slice(2)); },
    },
    settings: {
      get(k) {
        permit('settings');
        return own(input.settings, key(k)) ? input.settings[k] : undefined;
      },
      all() { return read('settings', input.settings, {}); },
    },
    media: {
      pick(kind) {
        propose('media', 'media.pick', () => {
          check(kind === 'image' || kind === 'audio');
          return { kind };
        });
      },
      asset,
    },
    debug: {
      log(value) { log('info', value); },
      warn(value) { log('warn', value); },
      error(value) { log('error', value); },
      elapsed() { permit('debug'); return Math.max(0, now() - start); },
    },
  };
  function sync(result) {
    check(!result || typeof result.then !== 'function', 'ASYNC');
  }
  for (const api of Object.values(mori)) Object.freeze(api);
  sync(install(Object.freeze(mori)));
  const list = listeners.get(event.type);
  if (list) for (const item of [...list]) {
    if (!list.has(item)) continue;
    const fn = item.fn;
    sync(fn(Object.freeze(copy(event))));
  }
  const subscriptions = external.filter(name => listeners.get(name)?.size);
  return { view, actions, storage, logs, subscriptions };
}
