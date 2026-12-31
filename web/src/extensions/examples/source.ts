import type { StudioExample } from '../studio-contract';

export function metadata(manifest: string): Pick<StudioExample, 'id' | 'name' | 'summary'> {
  const { id, name, description } = JSON.parse(manifest);
  return { id, name, summary: description };
}

export function example(manifest: string, main: string, readme: string, images: Record<string, string> = {}): StudioExample {
  return {
    ...metadata(manifest), files: [
      { path: 'manifest.json', text: manifest },
      { path: 'main.js', text: main },
      { path: 'README.md', text: readme },
      ...Object.entries(images).map(([path, url]) => {
        if (!url.startsWith('data:image/png;base64,')) throw new Error('内置示例图片未正确打包。');
        return { path, base64: url.slice(url.indexOf(',') + 1) };
      }),
    ],
  };
}
