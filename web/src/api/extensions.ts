// 开放生态：扩展与皮肤工坊前端 API 封装（对应 server-rs/src/api/extensions.rs）。
import { request } from './client';

export type ExtensionKind = 'theme' | 'widget';

export interface ThemeResolvedPayload {
  id: string;
  name: string;
  description: string;
  tokens: Record<string, string>;
  css: string;
  class_name?: string | null;
}

export interface InstalledExtensionRecord {
  id: string;
  name: string;
  version: string;
  kind: ExtensionKind;
  author: string;
  description: string;
  permissions: string[];
  enabled: boolean;
  installed_at: string;
  source_url?: string | null;
  source_branch?: string | null;
  source_type: string;
  theme_payload?: ThemeResolvedPayload | null;
}

export interface StarterMeta {
  id: string;
  name: string;
  kind: ExtensionKind;
  description: string;
}

export interface ExtensionHubListResponse {
  ok: boolean;
  safe_mode: boolean;
  trusted_origins: string[];
  extensions: InstalledExtensionRecord[];
  starters: StarterMeta[];
}

export interface InstallUrlResponse {
  ok: boolean;
  needs_trust?: boolean;
  host?: string;
  origin?: string;
  message?: string;
  extension?: InstalledExtensionRecord;
}

export interface ExtensionEntryResponse {
  ok: boolean;
  entry: {
    id: string;
    name: string;
    kind: ExtensionKind;
    html?: string | null;
    theme?: ThemeResolvedPayload | null;
  };
}

export async function listExtensions(): Promise<ExtensionHubListResponse> {
  return request<ExtensionHubListResponse>('/extensions');
}

export async function installExtensionBytes(
  contentBase64: string,
  filename?: string,
): Promise<{ ok: boolean; extension: InstalledExtensionRecord }> {
  return request('/extensions/install-bytes', {
    method: 'POST',
    body: JSON.stringify({ content_base64: contentBase64, filename }),
  });
}

export async function installExtensionUrl(params: {
  url: string;
  branch?: string;
  trustOrigin?: boolean;
}): Promise<InstallUrlResponse> {
  return request<InstallUrlResponse>('/extensions/install-url', {
    method: 'POST',
    body: JSON.stringify({
      url: params.url,
      branch: params.branch || undefined,
      trust_origin: Boolean(params.trustOrigin),
    }),
  });
}

export async function installStarterExtension(
  starterId: string,
): Promise<{ ok: boolean; extension: InstalledExtensionRecord }> {
  return request('/extensions/install-starter', {
    method: 'POST',
    body: JSON.stringify({ starter_id: starterId }),
  });
}

export async function toggleExtension(
  id: string,
  enabled: boolean,
): Promise<{ ok: boolean; extension: InstalledExtensionRecord }> {
  return request(`/extensions/${encodeURIComponent(id)}/toggle`, {
    method: 'POST',
    body: JSON.stringify({ enabled }),
  });
}

export async function updateExtensionFromSource(
  id: string,
): Promise<{ ok: boolean; extension: InstalledExtensionRecord }> {
  return request(`/extensions/${encodeURIComponent(id)}/update`, {
    method: 'POST',
  });
}

export async function uninstallExtension(id: string): Promise<{ ok: boolean }> {
  return request(`/extensions/${encodeURIComponent(id)}`, {
    method: 'DELETE',
  });
}

export async function setExtensionSafeMode(
  enabled: boolean,
): Promise<{ ok: boolean; safe_mode: boolean; extensions: InstalledExtensionRecord[] }> {
  return request('/extensions/safe-mode', {
    method: 'PUT',
    body: JSON.stringify({ enabled }),
  });
}

export async function getExtensionEntry(id: string): Promise<ExtensionEntryResponse> {
  return request<ExtensionEntryResponse>(`/extensions/${encodeURIComponent(id)}/entry`);
}
