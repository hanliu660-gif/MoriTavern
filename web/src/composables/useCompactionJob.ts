import { computed, ref, shallowReactive, watch } from 'vue';
import { getCompactionProgress, runCompactionNow } from '../api/compaction';

type Outcome = { message: string; failed?: boolean; changed?: boolean };

// 切换记忆库分页会卸载面板。仅在请求期间保留任务，重新打开时可继续查看进度。
const pending = shallowReactive(new Map<string, Promise<Outcome>>());

async function run(id: string, keep: number): Promise<Outcome> {
  try {
    const { compacted, indexed_segments: count } = await runCompactionNow(id, keep);
    const indexed = count > 0 ? `已为 ${count} 段原文建立索引` : '';
    if (compacted) return { message: indexed ? `已更新摘要，${indexed}。` : '已更新摘要。', changed: true };
    if (indexed) return { message: `${indexed}，摘要未变。` };
    return { message: `暂无可压缩的新增消息，保留最近 ${keep} 条原文。` };
  } catch (error) {
    return { message: `压缩失败，${(error as Error).message}`, failed: true };
  }
}

export function useCompactionJob(session: () => string | null, onResult: (result: Outcome) => void) {
  const job = computed(() => pending.get(session() ?? ''));
  const progress = ref('');

  function start(keep: number): void {
    const id = session();
    if (!id || pending.has(id)) return;
    const task = run(id, keep);
    pending.set(id, task);
    void task.then(() => pending.delete(id));
  }

  watch(job, (task, _, cleanup) => {
    const id = session();
    progress.value = '';
    if (!task || !id) return;
    const controller = new AbortController();
    const { signal } = controller;
    let timer: ReturnType<typeof setTimeout>;
    cleanup(() => {
      controller.abort();
      clearTimeout(timer);
    });
    void task.then((result) => {
      if (!signal.aborted && session() === id) onResult(result);
    });
    const poll = async (): Promise<void> => {
      try {
        const { phase, done, total } = await getCompactionProgress(id, signal);
        if (signal.aborted) return;
        const label = { indexing: '正在建立原文索引', summarizing: '正在生成摘要', checking: '正在核对出处', idle: '' }[phase];
        progress.value = label && phase !== 'summarizing' && total > 0 ? `${label}（${done}/${total} 段）` : label;
      } catch {
        // 查询失败不影响正在进行的压缩，最终结果以提交请求为准。
        if (!signal.aborted) progress.value = '';
      }
      if (!signal.aborted) timer = setTimeout(poll, 1000);
    };
    void poll();
  }, { immediate: true });

  return { start, progress, running: computed(() => !!job.value) };
}
