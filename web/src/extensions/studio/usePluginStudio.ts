import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch, type UnwrapNestedRefs } from 'vue';
import type { PackageFile, PluginEvent, PluginSettings, Scalar } from '../contract';
import type { StudioExampleEntry, StudioHost, StudioSource, StudioTurn } from '../studio-contract';
import {
  blankProject, checkFileSet, importResource, MANDATORY, MAX_ASSET, mutateFile, readManifest, uniqueId,
} from './files';
import { draftBook, DraftConflict, type DraftHead, type Work } from './drafts';
import { buildPrompt, reviewProposal, type Review } from './proposal';
import { makePreview, previewRequest, type PreviewState } from './preview';
import { inspectScript, type ScriptIssue } from './diagnostics';

export type Side = 'assistant' | 'preview' | 'history';
export type Pane = 'files' | 'edit' | Side;
type Decision = 'save' | 'confirm' | 'cancel';
interface Question { title: string; body: string; allowSave: boolean; confirmLabel: string }
interface Candidate extends Review { original: Work; issues: ScriptIssue[] }
const jobTitles = {
  load: '打开草稿', restore: '读取版本', save: '保存版本', remove: '删除草稿', import: '读取资源',
  generate: '等待 AI 提案', accept: '保存采纳前后的版本', preview: '运行模拟预览',
  check: '检查插件', install: '检查并安装', pack: '检查并导出',
};
type Job = keyof typeof jobTitles;
type Ticket = () => boolean;

function errorText(e: unknown): string {
  return e instanceof Error ? e.message : '操作失败，请重试。';
}

export function usePluginStudio(readHost: () => StudioHost, initial?: StudioSource) {
  const library = readHost().libraryId;
  const book = draftBook(library);
  const drafts = shallowRef<DraftHead[]>([]);
  const head = shallowRef<DraftHead | null>(null);
  const work = shallowRef<Work | null>(null);
  const saved = shallowRef<Work | null>(null);
  const past = shallowRef<Work[]>([]);
  const future = shallowRef<Work[]>([]);
  const dirty = computed(() => !!work.value && saved.value !== work.value);
  const pane = ref<Pane>('edit');
  const side = ref<Side>('assistant');
  const activePath = ref('main.js');
  const file = computed(() => work.value?.files.find(f => f.path === activePath.value));
  const selected = ref<string[]>([]);
  const sendHistory = ref(false);
  const proposal = shallowRef<Candidate | null>(null);
  const conflict = computed(() => !!proposal.value && proposal.value.original !== work.value);
  const issues = shallowRef<ScriptIssue[]>([]);
  const preview = shallowRef<PreviewState | null>(null);
  const appearance = ref({ dark: false, mobile: false });
  const settings = shallowRef<PluginSettings>({});
  let appliedSettings: PluginSettings = {};
  const storageIssue = ref('');
  const listing = ref(false);
  const notice = ref('');
  const error = ref('');
  const busy = ref<Job | ''>('');
  const progress = computed(() => busy.value && jobTitles[busy.value] + '…');
  const question = shallowRef<Question | null>(null);
  const locked = computed(() => !!question.value || (!!busy.value && busy.value !== 'generate'));
  let handleDecision: ((choice: Decision) => void) | null = null;
  let abortAI: AbortController | null = null;
  let epoch = 0;
  let listEpoch = 0;
  let disposed = false;
  let editGroup = '';
  let editTime = 0;
  const alive = () => !disposed && readHost().libraryId === library;
  const clearMessage = () => { notice.value = error.value = ''; };

  const loadingExample = ref('');
  let exampleTicket = 0;
  let exampleTimer: number | undefined;
  function cancelExample() {
    exampleTicket++;
    window.clearTimeout(exampleTimer);
    exampleTimer = undefined;
    loadingExample.value = '';
  }
  watch(readHost, cancelExample, { flush: 'sync' });

  async function openExample(entry: StudioExampleEntry) {
    if (!alive() || busy.value || work.value || question.value) return;
    if ('files' in entry) return openSource(entry);
    if (loadingExample.value === entry.id) return;
    cancelExample();
    clearMessage();
    const ticket = exampleTicket;
    loadingExample.value = entry.id;
    const fail = () => {
      if (!alive() || ticket !== exampleTicket) return;
      cancelExample();
      error.value = '未能打开这份本机示例。请重新选择示例，或新建空白插件。';
    };
    exampleTimer = window.setTimeout(fail, 10_000);
    try {
      const source = await entry.load();
      if (!alive() || ticket !== exampleTicket) return;
      const manifest = readManifest(source.files);
      if (source.id !== entry.id || manifest.id !== entry.id || source.name !== entry.name || manifest.name !== entry.name) {
        fail();
        return;
      }
      openSource(source);
    } catch {
      fail();
    }
  }

  async function run(job: Job, task: (valid: Ticket) => Promise<void>): Promise<boolean> {
    if (!alive() || busy.value || question.value) return false;
    cancelExample();
    const ticket = ++epoch;
    const valid = () => alive() && ticket === epoch;
    busy.value = job;
    clearMessage();
    try {
      await task(valid);
      return valid();
    } catch (e) {
      if (valid()) error.value = errorText(e);
      return false;
    } finally {
      if (valid()) busy.value = '';
    }
  }

  function ask(data: Question): Promise<Decision> {
    if (locked.value || !alive()) return Promise.resolve('cancel');
    cancelExample();
    question.value = data;
    return new Promise(resolve => { handleDecision = resolve; });
  }
  function answer(choice: Decision) {
    const resolve = handleDecision;
    handleDecision = null;
    question.value = null;
    resolve?.(choice);
  }
  function openPane(next: Pane) {
    pane.value = next;
    if (next !== 'files' && next !== 'edit') side.value = next;
  }
  function selectFile(path: string) {
    if (!work.value?.files.some(f => f.path === path)) return;
    activePath.value = path;
    openPane('edit');
  }

  async function refresh() {
    const ticket = ++listEpoch;
    listing.value = true;
    try {
      const next = await book.list();
      if (!alive() || ticket !== listEpoch) return;
      drafts.value = next;
      storageIssue.value = '';
    } catch (e) {
      if (alive() && ticket === listEpoch) storageIssue.value = errorText(e);
    } finally {
      if (alive() && ticket === listEpoch) listing.value = false;
    }
  }
  function setWork(next: Work | null) {
    if (work.value?.history !== next?.history) sendHistory.value = false;
    if (work.value?.files !== next?.files) {
      preview.value = null;
      settings.value = {};
      appliedSettings = {};
      issues.value = [];
      if (!next?.files.some(f => f.path === activePath.value)) activePath.value = 'main.js';
      selected.value = selected.value.filter(path => next?.files.some(f => f.path === path && f.text !== undefined));
    }
    work.value = next;
  }
  function start(next: Work | null, current: DraftHead | null = null) {
    clearMessage();
    head.value = current;
    saved.value = current ? next : null;
    past.value = [];
    future.value = [];
    editGroup = '';
    proposal.value = null;
    sendHistory.value = false;
    setWork(next);
    selected.value = [...MANDATORY];
    activePath.value = 'main.js';
    appearance.value = { dark: false, mobile: false };
    pane.value = 'edit';
    side.value = 'assistant';
  }
  function openSource(source: StudioSource = blankProject()) {
    if (!alive() || busy.value || work.value || question.value) return;
    cancelExample();
    try {
      checkFileSet(source.files);
      start({ name: source.name, files: source.files.map(f => ({ ...f })), history: [], instruction: '' });
    } catch (e) { error.value = errorText(e); }
  }
  async function load(id: string) {
    if (work.value) return false;
    return run('load', async valid => {
      const data = await book.load(id);
      if (valid()) start(data.work, data.head);
    });
  }
  async function removeDraft(item: DraftHead) {
    if (work.value || busy.value) return;
    const choice = await ask({
      title: '删除草稿？', body: '将删除「' + item.name + '」所有本机版本。已安装的插件不受影响。',
      confirmLabel: '删除草稿', allowSave: false,
    });
    if (choice !== 'confirm') return;
    await run('remove', async valid => {
      await book.remove(item.id, item.revision);
      if (valid()) {
        drafts.value = drafts.value.filter(d => d.id !== item.id);
        notice.value = '已删除本机草稿。';
        void refresh();
      }
    });
  }
  function record(next: Work, group = '') {
    const current = work.value;
    if (!current) return;
    const now = Date.now();
    if (!group || group !== editGroup || now - editTime > 750 || current === saved.value) {
      past.value = [...past.value.slice(-29), current];
    }
    editTime = now;
    editGroup = group;
    future.value = [];
    clearMessage();
    setWork(next);
  }
  function travel(forward: boolean) {
    const from = forward ? future : past;
    const to = forward ? past : future;
    const dest = from.value.at(-1);
    if (locked.value || !work.value || !dest) return;
    editGroup = '';
    to.value = [...to.value, work.value];
    from.value = from.value.slice(0, -1);
    clearMessage();
    setWork(dest);
  }
  function setName(name: string) {
    const w = work.value;
    if (w && !locked.value && w.name !== name) record({ ...w, name }, 'name');
  }
  function setInstruction(instruction: string) {
    const w = work.value;
    if (w && !locked.value && !busy.value && w.instruction !== instruction) record({ ...w, instruction }, 'instruction');
  }
  function shareText(path: string, include: boolean) {
    if (busy.value || !work.value?.files.some(f => f.path === path && f.text !== undefined)) return;
    const next = selected.value.filter(p => p !== path);
    selected.value = include ? [...next, path] : next;
  }
  function shareHistory(include: boolean) {
    if (!busy.value) sendHistory.value = include;
  }
  function editText(path: string, text: string) {
    const w = work.value;
    const current = w?.files.find(f => f.path === path);
    if (!w || locked.value || current?.text === undefined || text === current.text) return;
    record({ ...w, files: w.files.map(f => f.path === path ? { path, text } : f) }, 'text:' + path);
  }
  function changeFile(oldPath: string | null, next: PackageFile | null) {
    const w = work.value;
    if (!w || locked.value) return false;
    try {
      record({ ...w, files: mutateFile(w.files, oldPath, next) });
      if (next) selectFile(next.path);
      if (oldPath && oldPath !== next?.path) notice.value = '已修改文件，请检查代码中的引用。';
      return true;
    } catch (e) { error.value = errorText(e); return false; }
  }
  async function removeFile(path: string) {
    const w = work.value;
    if (!w || busy.value) return;
    const choice = await ask({
      title: '移除文件？', body: path + ' 将从当前草稿移除，之后可以撤销。',
      confirmLabel: '移除文件', allowSave: false,
    });
    if (choice === 'confirm' && w === work.value && alive()) changeFile(path, null);
  }
  async function addResource(input: File, path: string, replace = false) {
    const w = work.value;
    if (!w) return false;
    return run('import', async valid => {
      if (input.size > MAX_ASSET) throw new Error('单个资源不能超过 2 MiB。');
      const bytes = new Uint8Array(await input.arrayBuffer());
      if (!valid()) return;
      const files = await importResource(w.files, path, bytes, replace);
      if (!valid()) return;
      record({ ...w, files });
      selectFile(path);
      notice.value = '已更新清单中的资源列表。';
    });
  }

  function markSaved(current: DraftHead, value: Work) {
    head.value = current;
    saved.value = value;
    storageIssue.value = '';
    drafts.value = [current, ...drafts.value.filter(d => d.id !== current.id)];
    void refresh();
  }
  async function save(copy = false) {
    const value = work.value;
    if (!value) return false;
    const old = copy ? null : head.value;
    return run('save', async valid => {
      const result = await book.save(old?.id ?? uniqueId(), old?.revision ?? null, value, copy ? '另存副本' : '手动保存');
      if (!valid()) return;
      markSaved(result, value);
      notice.value = copy ? '已另存为本机副本，后续编辑会写入副本。' : '已保存版本 ' + result.revision + '。';
    });
  }
  async function restore(revision: number) {
    const current = head.value;
    if (!current) return false;
    return run('restore', async valid => {
      const previous = await book.load(current.id, revision);
      if (!valid()) return;
      if (previous.head.revision !== current.revision) throw new DraftConflict();
      record(previous.work);
      notice.value = '已载入版本 ' + revision + '。可以撤销，保存后会生成新版本。';
      openPane('edit');
    });
  }

  async function inspect(files: PackageFile[], valid: Ticket, tentative = false) {
    checkFileSet(files, true);
    const problems = await inspectScript(files.find(f => f.path === 'main.js')?.text ?? '', readManifest(files));
    if (!valid()) return;
    if (!tentative) issues.value = problems;
    const blocker = problems.find(issue => issue.severity === 'error');
    if (blocker) throw new Error('main.js 第 ' + blocker.line + ' 行 · ' + blocker.message);
    const result = await readHost().inspect(files.map(f => ({ ...f })));
    if (valid()) return { manifest: result.manifest, problems };
  }
  async function generate() {
    const original = work.value;
    if (!original || proposal.value) return false;
    return run('generate', async valid => {
      const paths = [...selected.value];
      const request = buildPrompt(original.instruction, original.files, paths, sendHistory.value ? original.history : []);
      const controller = new AbortController();
      abortAI = controller;
      try {
        const response = await readHost().propose(request, controller.signal);
        if (!valid()) return;
        const review = reviewProposal(original.files, paths, response);
        const check = await inspect(review.files, valid, true);
        if (!check || !valid()) return;
        proposal.value = { ...review, original, issues: check.problems };
        openPane('assistant');
      } finally {
        if (abortAI === controller) abortAI = null;
      }
    });
  }
  function cancelGeneration() {
    if (busy.value !== 'generate') return;
    epoch++;
    abortAI?.abort();
    busy.value = '';
    notice.value = '已取消等待，后续返回的改动会被忽略。';
  }
  function rejectProposal() {
    if (busy.value || locked.value) return;
    proposal.value = null;
    clearMessage();
    notice.value = '已放弃提案，当前草稿保持原样。';
  }
  async function applyProposal() {
    const plan = proposal.value;
    if (!plan || conflict.value) return false;
    return run('accept', async valid => {
      const original = plan.original;
      const history: StudioTurn[] = [
        ...original.history, { role: 'user', text: original.instruction }, { role: 'assistant', text: plan.summary },
      ];
      const next: Work = { ...original, files: plan.files, instruction: '', history: history.slice(-6) };
      const old = head.value;
      const result = await book.save(old?.id ?? uniqueId(), old?.revision ?? null, next, '采纳 AI', original);
      if (!valid()) return;
      record(next);
      markSaved(result, next);
      proposal.value = null;
      sendHistory.value = false;
      issues.value = plan.issues;
      selectFile(plan.edits.find(edit => edit.kind !== 'removed')?.path ?? 'main.js');
      notice.value = '已采纳并保存改动前后的两个版本。可以撤销或在版本中恢复。';
    });
  }

  async function perform(job: 'check' | 'install' | 'pack') {
    const files = work.value?.files;
    if (!files) return false;
    return run(job, async valid => {
      const result = await inspect(files, valid);
      if (!result || !valid()) return;
      const copy = files.map(f => ({ ...f }));
      if (job === 'check') {
        notice.value = result.problems.length ? '检查完成，请查看脚本提示。' : '清单、文件和脚本静态检查通过。';
        openPane('edit');
      } else if (job === 'pack') {
        await readHost().pack(copy);
        if (valid()) notice.value = '已导出插件包。请保留本机草稿以继续编辑。';
      } else {
        const installed = await readHost().install(copy);
        if (valid()) notice.value = installed ? '插件已安装，可返回插件列表管理。' : '已取消安装。';
      }
    });
  }
  async function simulate(event: PluginEvent = { type: 'start' }, reset = false) {
    const files = work.value?.files;
    if (!files || busy.value) return false;
    openPane('preview');
    return run('preview', async valid => {
      const result = await inspect(files, valid);
      if (!result || !valid()) return;
      const request = previewRequest(files, event, appearance.value, reset ? null : preview.value);
      const defaults = Object.fromEntries(Object.entries(result.manifest.settings).map(([id, opt]) => [id, opt.default]));
      const submitting = event.type === 'settings';
      if (submitting) {
        for (const [id, spec] of Object.entries(result.manifest.settings)) {
          const value = settings.value[id];
          if (spec.type === 'number' && (typeof value !== 'number' || !Number.isFinite(value) ||
            value < spec.min || value > spec.max)) {
            throw new Error(spec.label + ' 请填写 ' + spec.min + ' 到 ' + spec.max + ' 之间的数字。');
          }
        }
      }
      request.settings = reset ? defaults : { ...defaults, ...(submitting ? settings.value : appliedSettings) };
      const reply = await readHost().preview(request);
      if (!valid()) return;
      const next = makePreview(files, result.manifest, reply);
      appliedSettings = request.settings;
      if (!preview.value || submitting || reset) settings.value = { ...appliedSettings };
      preview.value = next;
    });
  }
  function setPreviewSetting(name: string, value: Scalar) {
    if (!busy.value) settings.value = { ...settings.value, [name]: value };
  }
  async function changeAppearance(field: 'mobile' | 'dark', enabled: boolean) {
    if (busy.value || locked.value) return;
    const previous = appearance.value;
    appearance.value = { ...previous, [field]: enabled };
    if (!preview.value) return;
    const event: PluginEvent = field === 'dark' && preview.value.subscriptions.includes('theme')
      ? { type: 'theme', text: enabled ? 'dark' : 'light' } : { type: 'start' };
    if (!(await simulate(event))) appearance.value = previous;
  }

  async function requestClose(): Promise<boolean> {
    if (locked.value || !alive()) return false;
    if (!dirty.value && !proposal.value && !busy.value) {
      cancelExample();
      return true;
    }
    const pending = busy.value === 'generate' || proposal.value;
    const choice = await ask({
      title: '离开当前草稿？',
      body: (dirty.value ? '当前有未保存的修改。' : '') + (pending ? '离开会停止等待并放弃尚未采纳的提案。' : ''),
      allowSave: dirty.value, confirmLabel: dirty.value ? '放弃修改' : '放弃提案',
    });
    if (choice === 'cancel' || !alive()) return false;
    cancelGeneration();
    if (choice === 'save') return save();
    return true;
  }
  async function goHome() {
    if (await requestClose() && alive()) {
      start(null);
      void refresh();
    }
  }
  function beforeUnload(event: BeforeUnloadEvent) {
    if (dirty.value || busy.value || proposal.value) {
      event.preventDefault();
      event.returnValue = true;
    }
  }

  onMounted(() => {
    window.addEventListener('beforeunload', beforeUnload);
    void refresh();
    if (initial) openSource(initial);
  });
  onBeforeUnmount(() => {
    disposed = true;
    cancelExample();
    epoch++;
    abortAI?.abort();
    answer('cancel');
    window.removeEventListener('beforeunload', beforeUnload);
  });
  return {
    drafts, work, head, dirty, file, activePath, pane, side, selected, sendHistory, proposal, conflict, issues,
    preview, appearance, settings, listing, storageIssue, notice, error, busy, progress, locked, question,
    canUndo: computed(() => !!past.value.length), canRedo: computed(() => !!future.value.length),
    undo: () => travel(false), redo: () => travel(true), setName, setInstruction, editText, changeFile,
    selectFile, addResource, removeFile, openPane, refresh, load, openSource, removeDraft, save, restore,
    generate, cancelGeneration, rejectProposal, applyProposal, perform, simulate, setPreviewSetting,
    changeAppearance, shareText, shareHistory,
    requestClose, goHome, answer, openExample, loadingExample,
  };
}

export type Studio = UnwrapNestedRefs<ReturnType<typeof usePluginStudio>>;
