import { expect, it } from 'vitest';
import { checkTransferFile, readChatMessages } from './transferFiles';

it('数据库文件在单文件、目录和整库备份入口都不可迁入', () => {
  for (const name of ['archive.DB', '/local/old.db ']) expect(() => checkTransferFile(name)).toThrow('不支持');
  expect(() => checkTransferFile('card.charx')).not.toThrow();
  expect(() => checkTransferFile('backup.zip.001')).not.toThrow();
});

it('识别导出的会话及消息数组，拒绝混杂的无效消息', () => {
  const messages = [{ role: 'assistant', content: '示例' }];
  expect(readChatMessages({ messages })).toEqual(messages);
  expect(readChatMessages(messages)).toEqual(messages);
  expect(readChatMessages([...messages, {}])).toBeNull();
});
