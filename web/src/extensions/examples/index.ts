import type { StudioExample } from '../studio-contract';
import { loadPaper } from './paper';
import { loadJournal } from './journal';

/** 兼容一次性读取全部示例的宿主，每次创建独立文件副本。 */
export function officialExamples(): StudioExample[] {
  return [loadPaper(), loadJournal()];
}
