import { shallowRef } from 'vue';

export type MvuDialogAction = 'pin' | 'replay' | 'retry' | 'compact';

export interface MvuChoice {
  end: number;
  start: number;
  keep: number;
}

export interface MvuPreview {
  description: string;
  changes?: Array<{ path: string; from: string; to: string }>;
  save?: () => Promise<string>;
}

export interface MvuDialog {
  action: MvuDialogAction;
  floors: Array<{ index: number; label: string; saved: boolean; pinned: boolean }>;
  model?: string;
  valid: () => boolean;
  preview: (choice: MvuChoice, signal: AbortSignal) => Promise<MvuPreview>;
}

export const mvuDialog = shallowRef<(MvuDialog & { close: () => void }) | null>(null);

export function openMvuDialog(options: MvuDialog): Promise<void> {
  if (mvuDialog.value || !options.valid()) return Promise.resolve();
  return new Promise<void>(resolve => {
    const dialog = {
      ...options,
      close() {
        if (mvuDialog.value !== dialog) return;
        mvuDialog.value = null;
        resolve();
      },
    };
    mvuDialog.value = dialog;
  });
}
