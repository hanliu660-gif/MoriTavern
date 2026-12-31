import { ImageSpendRequired, submitImageSpend, type ImageSpendTargets } from '../api/imageGen';
import { askConfirm } from './useFeedback';

/** 只准备一次。最多依次确认一次模型、一次图片，两次操作互相独立。 */
export async function withImageSpendConfirmation<K extends keyof ImageSpendTargets>(
  target: K, prepare: () => Promise<ImageSpendTargets[K]>, current: () => boolean = () => true,
): Promise<ImageSpendTargets[K] | null> {
  let request: () => Promise<ImageSpendTargets[K] | null> = prepare;
  let modelId: string | undefined;
  let approvedImage = false;
  for (let step = 0; step < 3; step++) {
    try {
      return await request();
    } catch (e: unknown) {
      if (!(e instanceof ImageSpendRequired)) throw e;
      const model = e.code === 'MODEL_SPEND_CONFIRM_REQUIRED';
      const allowed = model ? target !== 'direct' && target !== 'inpaint'
        : target !== 'dna' && target !== 'style' && target !== 'comfy';
      const id = e.confirmationId;
      if (!allowed || !id.trim() || approvedImage || (modelId && (model || modelId === id))) break;

      const approved = current() && await askConfirm({
        title: model ? '辅助模型调用确认' : e.code === 'ANLAS_CONFIRM_REQUIRED' ? 'NovelAI Anlas 花费确认' : '生图费用确认',
        message: e.message,
        confirmText: model ? '确认调用模型' : '确认继续生成',
        cancelText: '取消',
      }) && current();

      // 改词的请求在模型执行后转交给出图管线，图片决定不回到改词端点。
      request = target === 'rewrite' && !model
        ? () => submitImageSpend(target, id, approved, true)
        : () => submitImageSpend(target, id, approved);
      if (!approved) return request();
      if (model) modelId = id;
      else approvedImage = true;
    }
  }
  throw new Error('费用确认步骤异常，已停止。请先检查记录与额度，避免重复扣费。');
}
