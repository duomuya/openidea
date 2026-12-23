/** Which FBIP developer studio dialog is open, and the paths its action was invoked on. */
import { create } from "zustand";

export type FbipDialog =
  | { kind: "home"; id: number }
  | { kind: "patch"; paths: string[]; id: number }
  | { kind: "createModule"; id: number }
  | { kind: "createComponent"; paths: string[]; id: number }
  | null;

interface FbipDialogState {
  current: FbipDialog;
  openHome(): void;
  openPatch(paths: string[]): void;
  openCreateModule(): void;
  openCreateComponent(paths: string[]): void;
  close(): void;
}

let nextId = 1;

export const useFbipDialog = create<FbipDialogState>((set) => ({
  current: null,
  openHome: () => set({ current: { kind: "home", id: nextId++ } }),
  openPatch: (paths) => set({ current: { kind: "patch", paths, id: nextId++ } }),
  openCreateModule: () => set({ current: { kind: "createModule", id: nextId++ } }),
  openCreateComponent: (paths) => set({ current: { kind: "createComponent", paths, id: nextId++ } }),
  close: () => set({ current: null }),
}));

export const openHomeDialog = () => useFbipDialog.getState().openHome();
export const openPatchDialog = (paths: string[]) => useFbipDialog.getState().openPatch(paths);
export const openCreateModuleDialog = () => useFbipDialog.getState().openCreateModule();
export const openCreateComponentDialog = (paths: string[]) => useFbipDialog.getState().openCreateComponent(paths);
