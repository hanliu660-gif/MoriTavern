import { describe, expect, it } from 'vitest';
import { sniffStBinaryFile, sniffStChatJsonl, sniffStJsonAsset } from './stFileSniffer';

describe('stFileSniffer: 7 类 SillyTavern 独立文件嗅探', () => {
  it('识别 PNG / CHARX 二进制角色卡并给出压缩去元数据提示', () => {
    const png = sniffStBinaryFile('Seraphina.png');
    expect(png?.kind).toBe('character_binary');
    expect(png?.summary).toContain('二次压缩');
    expect(sniffStBinaryFile('card.charx')?.kind).toBe('character_binary');
    expect(sniffStBinaryFile('notes.json')).toBeNull();
  });

  it('识别 .jsonl 及移动端改名 .json/.txt 的 ST 聊天记录', () => {
    const jsonl = [
      JSON.stringify({ user_name: '千夏', character_name: 'Seraphina', chat_metadata: {} }),
      JSON.stringify({ name: '千夏', is_user: true, mes: '早安' }),
      JSON.stringify({ name: 'Seraphina', is_user: false, mes: '你好', swipes: ['你好', '早安'] }),
    ].join('\n');
    const hit = sniffStChatJsonl(jsonl, 'chat_backup.txt');
    expect(hit?.kind).toBe('chat_jsonl');
    if (hit?.kind !== 'chat_jsonl') throw new Error('expected chat_jsonl');
    expect(hit.charName).toBe('Seraphina');
    expect(hit.lineCount).toBe(2);
  });

  it('识别 ST 独立正则（单对象与数组）', () => {
    const single = sniffStJsonAsset(
      { scriptName: '去思考', findRegex: '/<think>/g', replaceString: '' },
      'r.json',
    );
    expect(single?.kind).toBe('regex_scripts');
    const arr = sniffStJsonAsset(
      [{ scriptName: 'A', findRegex: '/a/g', replaceString: 'b' }],
      'list.json',
    );
    expect(arr?.kind).toBe('regex_scripts');
    if (arr?.kind === 'regex_scripts') expect(arr.items).toHaveLength(1);
  });

  it('识别 ST 世界书 / QuickReplies v2 / Persona（自动过滤幽灵空键）/ 角色卡 JSON', () => {
    const wb = sniffStJsonAsset({ entries: { '0': { content: '设定' } } }, 'world.json');
    expect(wb?.kind).toBe('worldbook');

    const qr = sniffStJsonAsset(
      { version: 2, qrList: [{ label: '继续', title: '继续推进', message: '继续' }] },
      'qr.json',
    );
    expect(qr?.kind).toBe('quick_replies');
    if (qr?.kind === 'quick_replies') expect(qr.items[0].name).toBe('继续推进');

    const persona = sniffStJsonAsset(
      {
        personas: { 'qianxia.png': '千夏', 'user-default.png': '' },
        persona_descriptions: { 'qianxia.png': { description: '旅人' }, 'user-default.png': { description: '' } },
      },
      'personas.json',
    );
    expect(persona?.kind).toBe('personas');
    if (persona?.kind === 'personas') expect(persona.count).toBe(1);

    const card = sniffStJsonAsset(
      { spec: 'chara_card_v2', data: { name: '爱丽丝', description: 'desc', first_mes: 'hi' } },
      'alice.json',
    );
    expect(card?.kind).toBe('character_json');
  });
});
