import { describe, it, expect } from 'vitest';
import {
  cssAspectRatio,
  extractInlineImageTags,
  parseImgSlashCommand,
  stripInlineImageTagsForDisplay,
} from './imageTags';

describe('imageTags 社区标签与 /img 命令解析', () => {
  it('解析社区 3 大内联标签并按顺序提取', () => {
    const raw = [
      '雨夜街灯亮起。',
      '<images>rainy neon street, reflection</images>',
      '少女抬头看去。',
      'image###silver hair, umbrella|bad hands###',
      '[ILLUST: 月光下的图书馆 | 1girl, library, moonlight]',
    ].join('\n');

    const hits = extractInlineImageTags(raw);
    expect(hits).toHaveLength(3);
    expect(hits[0].kind).toBe('images');
    expect(hits[1].kind).toBe('starlight');
    expect(hits[1].negative).toBe('bad hands');
    expect(hits[2].kind).toBe('illust');
    expect(hits[2].description).toBe('月光下的图书馆');
    expect(hits[2].tags).toBe('1girl, library, moonlight');

    const cleaned = stripInlineImageTagsForDisplay(raw);
    expect(cleaned).not.toContain('<images>');
    expect(cleaned).not.toContain('image###');
    expect(cleaned).not.toContain('[ILLUST');
    expect(cleaned).toContain('雨夜街灯亮起。');
  });

  it('支持自定义正则捕获组', () => {
    const hits = extractInlineImageTags('正文 <pic>sunset harbor</pic> 结尾', {
      parse_images_tag: false,
      parse_starlight_tag: false,
      parse_illust_tag: false,
      custom_regex: '<pic>([\\s\\S]*?)</pic>',
    });
    expect(hits).toHaveLength(1);
    expect(hits[0].tags).toBe('sunset harbor');
  });

  it('解析 /img 斜杠命令全部可选参数', () => {
    const parsed = parseImgSlashCommand('/img starlit train station --aspect 16:9 --profile default-novelai --neg blurry, text');
    expect(parsed).toEqual({
      prompt: 'starlit train station',
      aspect: '16:9',
      profileId: 'default-novelai',
      negative: 'blurry, text',
    });
    expect(parseImgSlashCommand('hello world')).toBeNull();
  });

  it('安全换算 CSS aspect-ratio', () => {
    expect(cssAspectRatio('16:9')).toBe('16 / 9');
    expect(cssAspectRatio('invalid')).toBe('2 / 3');
  });
});
