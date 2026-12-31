import { ref, shallowRef } from 'vue';
import { askConfirm, showToast, type ConfirmOptions } from '../composables/useFeedback';
import { pluginApi, targetOf, type Source } from './api';
import type { PluginInfo, PluginLibrary, PluginSettings } from './contract';
import { approvalText } from './permissions';
import type { createRuntime } from './runtime';

export type Archived = PluginLibrary['retained'][number];
type RecordRef = PluginInfo | Archived;

function newer(next: string, previous: string): boolean {
  // The package reader accepts u64 segments, beyond the range of exact JS numbers.
  const old = previous.split('.');
  for (const [i, segment] of next.split('.').entries()) {
    const left = segment.replace(/^0+(?=\d)/, '');
    const right = old[i].replace(/^0+(?=\d)/, '');
    if (left.length !== right.length) return left.length > right.length;
    if (left !== right) return left > right;
  }
  return false;
}
function stale(): never {
  throw new Error('插件或资料库已更改，请刷新后再试。');
}

export function createManagement(runtime: ReturnType<typeof createRuntime>, safeBoot: () => boolean) {
  const library = shallowRef<PluginLibrary | null>(null);
  const error = ref('');
  const busy = ref('');
  const loading = ref(false);
  let request = 0;
  let closed = false;

  function close() {
    closed = true;
    ++request;
    library.value = null;
    loading.value = false;
    runtime.clear();
  }
  async function refresh(retry?: string, changed?: string, initial?: PluginLibrary) {
    if (closed) return;
    const serial = ++request;
    loading.value = true;
    try {
      const data = initial ?? await pluginApi.library();
      if (serial !== request) return;
      if (!data?.libraryId || !Array.isArray(data.items) || !Array.isArray(data.retained)) throw new Error('未能读取插件清单。');
      if (library.value?.libraryId !== data.libraryId || safeBoot() || data.safeMode) runtime.clear();
      library.value = data;
      error.value = '';
      if (!safeBoot()) await runtime.sync(data, retry, changed);
    } catch (cause) {
      if (serial !== request) return;
      runtime.clear();
      library.value = null;
      error.value = cause instanceof Error ? cause.message : '未能读取插件清单。';
    } finally { if (serial === request) loading.value = false; }
  }
  function current(id?: string): PluginLibrary {
    const lib = library.value;
    if (closed || !lib || (id && lib.libraryId !== id)) stale();
    return lib;
  }
  function check(lib: PluginLibrary) {
    if (current(lib.libraryId) !== lib) stale();
  }
  function resolve(lib: PluginLibrary, item: RecordRef) {
    check(lib);
    const t = targetOf(lib.libraryId, item);
    const same = 'manifest' in item
      ? lib.items.some(p => p.manifest.id === t.id && p.revision === t.revision && p.digest === item.digest)
      : lib.retained.some(row => row.id === t.id && row.revision === t.revision);
    if (!same) stale();
    return t;
  }
  async function confirm(lib: PluginLibrary, options: ConfirmOptions) {
    check(lib);
    const allowed = await askConfirm(options);
    check(lib);
    return allowed;
  }
  async function write(
    action: string, task: (lib: PluginLibrary) => Promise<boolean>, changed?: string,
  ): Promise<boolean> {
    if (busy.value) return false;
    const lib = current();
    busy.value = action;
    try {
      if (!await task(lib)) return false;
      if (!closed && library.value?.libraryId === lib.libraryId) await refresh(undefined, changed);
      return true;
    } catch (cause) {
      if (!closed && library.value === lib) await refresh();
      throw cause;
    } finally { busy.value = ''; }
  }
  async function stop(lib: PluginLibrary, item: PluginInfo) {
    if (item.enabled) await runtime.stop(item.manifest.id);
    check(lib);
  }
  function install(source: Source, live = () => true) {
    return write('安装插件', async lib => {
      if (!live()) stale();
      const { manifest, digest, files } = await pluginApi.inspect(source);
      const existing = lib.items.find(p => p.manifest.id === manifest.id);
      const sealed = lib.retained.find(p => p.id === manifest.id);
      if (existing && !newer(manifest.version, existing.manifest.version)) throw new Error('此标识已安装。请先提高插件版本号。');
      if (!live()) stale();
      const title = existing ? '更新插件？' : '安装插件？';
      const message = approvalText(manifest, existing?.manifest) + '\n\n安装后处于停用状态。请确认来源可信。';
      if (!await confirm(lib, { title, message, confirmText: existing ? '更新' : '安装' })) return false;
      if (sealed && !await confirm(lib, {
        title: '允许复用已保留的数据？',
        message: '此标识曾用于另一个安装包。启用后，新插件将可使用原有设置和私有数据。取消后保留数据并终止安装。',
        confirmText: '复用并安装', danger: true,
      })) return false;
      const pack = source.archive !== undefined ? { archive: source.archive, digest } : await pluginApi.pack(files);
      if (pack.digest !== digest) throw new Error('安装内容已经变化，请重新检查。');
      check(lib);
      if (!live()) stale();
      if (existing) await stop(lib, existing);
      if (!live()) stale();
      await pluginApi.install(lib.libraryId, pack, existing?.revision ?? sealed?.revision ?? null, !!sealed);
      return true;
    });
  }

  function enable(item: PluginInfo) {
    return write('启用插件', async lib => {
      const target = resolve(lib, item);
      if (lib.safeMode || safeBoot()) throw new Error('请先退出安全模式。');
      if (item.enabled) return false;
      const mf = item.manifest;
      if (!await confirm(lib, { title: '授权并启用插件？', message: approvalText(mf), confirmText: '授权并启用' })) return false;
      const theme = mf.types.includes('theme') && lib.items.find(p => p.enabled && p.manifest.types.includes('theme'));
      if (theme) {
        if (!await confirm(lib, {
          title: '切换主题插件？',
          message: '将先停用「' + theme.manifest.name + '」，再启用「' + mf.name + '」。',
          confirmText: '切换主题',
        })) return false;
        await stop(lib, theme);
        await pluginApi.disable(resolve(lib, theme));
      }
      check(lib);
      if (safeBoot()) stale();
      await pluginApi.enable(target, [...mf.permissions]);
      return true;
    });
  }
  function disable(item: PluginInfo) {
    return write('停用插件', async lib => {
      const t = resolve(lib, item);
      await stop(lib, item);
      await pluginApi.disable(t);
      return true;
    });
  }
  function rollback(item: PluginInfo) {
    return write('回退版本', async lib => {
      const t = resolve(lib, item);
      if (!item.previous) throw new Error('没有可回退的版本。');
      if (!await confirm(lib, {
        title: '回退到上一版？',
        message: approvalText(item.previous, item.manifest) + '\n\n回退后插件将停用。仅能回退一次，私有数据沿用当前内容。',
        confirmText: '回退版本', danger: true,
      })) return false;
      await stop(lib, item);
      await pluginApi.rollback(t);
      return true;
    });
  }
  function uninstall(item: RecordRef, deleteData: boolean) {
    return write('卸载插件', async lib => {
      const t = resolve(lib, item);
      const installed = 'manifest' in item;
      if (!installed && !deleteData) return false;
      if (!await confirm(lib, {
        title: installed ? '卸载插件？' : '移除保留的数据？',
        message: (installed ? item.manifest.name : item.id) + (deleteData
          ? '\n将删除设置与独立数据。建议先导出一份。' : '\n设置与独立数据会保留，可在重装时恢复。'),
        danger: true, confirmText: deleteData ? '继续' : '卸载并保留数据',
      })) return false;
      if (deleteData && !await confirm(lib, {
        title: '永久删除插件数据？', danger: true, confirmText: '永久删除',
        message: '将清除 ' + t.id + ' 的全部插件数据。此操作无法撤销。',
      })) return false;
      if (installed) await stop(lib, item);
      await pluginApi.uninstall(t, deleteData);
      return true;
    });
  }
  function toggleSafeMode() {
    return write('切换安全模式', async lib => {
      const entering = !lib.safeMode;
      if (!await confirm(lib, {
        title: entering ? '停用全部插件？' : '退出插件安全模式？',
        message: entering ? '立即停止插件并恢复酒馆原有界面。插件与数据都会保留。' : '退出后仍需逐个启用插件。',
        confirmText: entering ? '进入安全模式' : '退出安全模式',
      })) return false;
      runtime.clear();
      await pluginApi.safeMode(lib.libraryId, entering, !entering);
      return true;
    });
  }
  function saveSettings(item: PluginInfo, settings: PluginSettings) {
    return write('保存插件设置', async lib => {
      await pluginApi.saveSettings(resolve(lib, item), settings);
      return true;
    }, item.manifest.id);
  }
  async function source(item: PluginInfo) {
    const lib = current();
    const pkg = await pluginApi.source(resolve(lib, item));
    check(lib);
    if (pkg.digest !== item.digest || pkg.manifest.id !== item.manifest.id) stale();
    return { name: item.manifest.name, files: pkg.files };
  }
  async function exportData(item: RecordRef) {
    const lib = current();
    const target = resolve(lib, item);
    if (!await confirm(lib, {
      title: '导出插件数据？',
      message: '将保存 ' + target.id + ' 的设置和独立数据。文件未加密，可能包含剧情摘录，请妥善保管。',
      confirmText: '导出 JSON',
    })) return false;
    const data = await pluginApi.exportData(target);
    const { saveExportFile, formatExportLocation } = await import('../exportFile');
    check(lib);
    if (data.id !== target.id) stale();
    const res = await saveExportFile(target.id + '-data.json', JSON.stringify(data, null, 2));
    if (res.saved) showToast(formatExportLocation(res), 'success');
    return res.saved;
  }
  return {
    library, loading, error, busy, refresh, close, install, source, enable, disable, rollback,
    uninstall, toggleSafeMode, saveSettings, exportData,
  };
}
