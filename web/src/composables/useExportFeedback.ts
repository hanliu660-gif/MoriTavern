// 导出结果统一提示（L2 编排层）：
//  - 清晰展示真实保存位置（桌面绝对路径 / 安卓 下载/MoriTavern/... / 浏览器下载目录）；
//  - 桌面端落盘后自动在 Toast 中附带「打开所在目录」一键定位按钮，并延长停留时间便于查看路径。
import {
  formatExportLocation,
  revealExportedFile,
  type ExportResult,
} from '../exportFile';
import { showToast } from './useFeedback';

/**
 * 汇报一次成功导出：
 *  1. 弹出带保存位置（桌面端含「打开所在目录」按钮）的全局 Toast；
 *  2. 返回单行完整文案供组件内联反馈条复用。
 * 若 `res.saved === false`（用户取消保存对话框），静默返回空串。
 */
export function reportExportSuccess(res: ExportResult, title?: string): string {
  if (!res.saved) return '';
  const heading = title?.trim() || `已导出：${res.fileName}`;
  const locLine = formatExportLocation(res);
  const toastMessage = locLine ? `${heading}\n${locLine}` : heading;
  const savedPath = res.path;
  const action = savedPath
    ? {
        label: '打开所在目录',
        onClick: () => revealExportedFile(savedPath),
      }
    : undefined;
  showToast(toastMessage, 'success', savedPath ? 7000 : 5000, action);
  return locLine ? `${heading}（${locLine}）` : heading;
}
