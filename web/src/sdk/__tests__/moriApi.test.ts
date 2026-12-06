import { describe, expect, it } from 'vitest';
import {
  applyInstalledThemeRecords,
  buildMoriPublicApi,
  MORI_API_VERSION,
} from '../moriApi';
import { themeRegistry } from '../../theme/registry';
import type { InstalledExtensionRecord } from '../../api/extensions';

describe('moriApi SDK & theme extension sync', () => {
  it('exposes frozen v1 public API capabilities', () => {
    const api = buildMoriPublicApi();
    expect(api.apiVersion).toBe(MORI_API_VERSION);
    expect(api.capabilities.themes).toBe(true);
    expect(api.capabilities.widgets).toBe(true);
    expect(api.capabilities.promptInspector).toBe(true);
    expect(api.capabilities.nativeDialects).toContain('gemini');
  });

  it('registers enabled theme packs and unregisters them under safe mode', () => {
    const sample: InstalledExtensionRecord[] = [
      {
        id: 'test-parchment',
        name: '测试羊皮纸',
        version: '1.0.0',
        kind: 'theme',
        author: 'tester',
        description: 'desc',
        permissions: ['theme:tokens'],
        enabled: true,
        installed_at: '2026-12-07T00:00:00Z',
        source_type: 'starter',
        theme_payload: {
          id: 'test-parchment',
          name: '测试羊皮纸',
          description: 'desc',
          tokens: { '--sv-accent': '#a85d1a' },
          css: '',
        },
      },
    ];

    const active = applyInstalledThemeRecords(sample, false);
    expect(active).toEqual(['test-parchment']);
    expect(themeRegistry.list().some((t) => t.id === 'test-parchment')).toBe(true);

    // Safe mode unregisters all third-party theme packs cleanly
    const inSafe = applyInstalledThemeRecords(sample, true);
    expect(inSafe).toEqual([]);
    expect(themeRegistry.list().some((t) => t.id === 'test-parchment')).toBe(false);
  });
});
