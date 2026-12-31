import { readFileSync } from 'node:fs';
import { expect, it } from 'vitest';
import { projectLicense } from './projectLicense';

it('关于页面内置的许可条款与发行包根目录 LICENSE 完整一致', () => {
  const source = readFileSync(new URL('../../../../LICENSE', import.meta.url), 'utf8');
  const normalize = (text: string) => text.replace(/\r\n/g, '\n').trim();
  expect(normalize(source).length).toBeGreaterThan(0);
  expect(normalize(projectLicense) === normalize(source)).toBe(true);
});
