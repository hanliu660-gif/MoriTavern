import type { InspectedPackage, PackageFile, PluginEvent, PluginSettings, PluginStorage, RunResult } from './contract';
export interface StudioExample { id: string; name: string; summary: string; files: PackageFile[] }
export type StudioExampleEntry = StudioExample | (Omit<StudioExample, 'files'> & {
  load: () => Promise<StudioExample>;
});
export interface StudioSource { name: string; files: PackageFile[] }
export type ProposedEdit = { path: string; text: string } | { path: string; remove: true };
export interface StudioProposal { summary: string; changes: ProposedEdit[] }
export interface StudioTurn { role: 'user' | 'assistant'; text: string }
export interface StudioPrompt {
  instruction: string;
  files: PackageFile[];
  history: StudioTurn[];
}
export interface PreviewRequest {
  appearance?: { dark: boolean; mobile: boolean };
  files: PackageFile[];
  event: PluginEvent;
  storage?: PluginStorage;
  settings?: PluginSettings;
}
export interface StudioHost {
  libraryId: string;
  examples: StudioExampleEntry[];
  inspect(files: PackageFile[]): Promise<InspectedPackage>;
  preview(request: PreviewRequest): Promise<RunResult>;
  propose(request: StudioPrompt, signal: AbortSignal): Promise<StudioProposal>;
  pack(files: PackageFile[]): Promise<void>;
  install(files: PackageFile[]): Promise<boolean>;
}
export interface StudioHandle { requestClose(): Promise<boolean> }

