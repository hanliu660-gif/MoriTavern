import { ref, watch } from 'vue';

// 先定位当前页，只有真实切换才播放动画。调用方保留原有 v-show 或 v-if 生命周期。
export function useTabDirection<T extends string>(current: () => T, order: readonly T[], visible = () => true) {
  const direction = ref('');
  watch([current, visible], ([next, shown], [previous, wasShown]) => {
    // 父页重新显示时不重播上一次的标签动画。
    if (!shown || !wasShown || next === previous) {
      direction.value = '';
      return;
    }
    direction.value = order.indexOf(next) > order.indexOf(previous) ? 'sv-turn-next' : 'sv-turn-prev';
  });
  return direction;
}
