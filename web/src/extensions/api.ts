import { request } from '../api/client';
import type {
  Capability, HostContext, InspectedPackage, PackageFile, PluginEvent, PluginInfo, PluginLibrary,
  PluginSettings, PluginStorage, RunResult,
} from './contract';

export interface Target { libraryId: string; id: string; revision: string }
export interface Packed { archive: string; digest: string }
export interface PrivateData { id: string; version: string; settings: PluginSettings; storage: PluginStorage }
export type Source = { archive: string; files?: never } | { files: PackageFile[]; archive?: never };

export function targetOf(libraryId: string, item: PluginInfo | Omit<Target, 'libraryId'>): Target {
  return { libraryId, id: 'manifest' in item ? item.manifest.id : item.id, revision: item.revision };
}

function post<T>(path: string, payload: unknown, signal?: AbortSignal): Promise<T> {
  return request('/mori/v1/' + path, { method: 'POST', body: JSON.stringify(payload), signal });
}

export const pluginApi = {
  library: () => request<PluginLibrary>('/mori/v1/library', { cache: 'no-store' }),
  inspect: (source: Source) => post<InspectedPackage>('inspect', source),
  pack: (files: PackageFile[]) => post<Packed>('pack', { files }),
  install: (libraryId: string, { archive, digest }: Packed, expectedRevision: string | null, reuseData: boolean) =>
    post<PluginInfo>('install', { libraryId, archive, digest, expectedRevision, reuseData }),
  source: (t: Target) => post<InspectedPackage>('source', t),
  enable: (t: Target, permissions: Capability[]) => post<PluginInfo>('enable', { ...t, permissions }),
  disable: (t: Target) => post<PluginInfo>('disable', t),
  rollback: (t: Target) => post<PluginInfo>('rollback', t),
  uninstall: (t: Target, deleteData: boolean) => post<{ ok: true }>('uninstall', { ...t, deleteData }),
  exportData: (t: Target) => post<PrivateData>('export-data', t),
  saveSettings: (t: Target, settings: PluginSettings) => post<PluginInfo>('settings', { ...t, settings }),
  safeMode: (libraryId: string, enabled: boolean, expectedSafeMode: boolean) =>
    post<PluginLibrary>('safe-mode', { libraryId, enabled, expectedSafeMode }),
  preview: (files: PackageFile[], event: PluginEvent, context: HostContext, storage: PluginStorage, settings: PluginSettings) =>
    post<RunResult>('preview', { files, event, context, storage, settings }),
  run: (t: Target, event: PluginEvent, context: HostContext, signal?: AbortSignal) =>
    post<RunResult>('run', { ...t, event, context }, signal),
};
export type PluginApi = typeof pluginApi;
