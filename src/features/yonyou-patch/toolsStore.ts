/** Which yonyou patch tool dialog is open (front-end patch, NCC decompiler, …). */
import { create } from "zustand";

export type ToolDialog =
  | { kind: "frontend"; detectedRoot: string; id: number }
  | { kind: "ncc"; id: number }
  | { kind: "commonDecompiler"; id: number }
  | { kind: "auth"; id: number }
  | { kind: "multiLang"; id: number };

interface ToolsDialogState {
  current: ToolDialog | null;
  openFrontend(detectedRoot: string): void;
  openNcc(): void;
  openCommonDecompiler(): void;
  openAuth(): void;
  openMultiLang(): void;
  close(): void;
}

let nextId = 1;

export const useToolsDialog = create<ToolsDialogState>((set) => ({
  current: null,
  openFrontend: (detectedRoot) => set({ current: { kind: "frontend", detectedRoot, id: nextId++ } }),
  openNcc: () => set({ current: { kind: "ncc", id: nextId++ } }),
  openCommonDecompiler: () => set({ current: { kind: "commonDecompiler", id: nextId++ } }),
  openAuth: () => set({ current: { kind: "auth", id: nextId++ } }),
  openMultiLang: () => set({ current: { kind: "multiLang", id: nextId++ } }),
  close: () => set({ current: null }),
}));

export const openFrontendDialog = (detectedRoot: string) => useToolsDialog.getState().openFrontend(detectedRoot);
export const openNccDialog = () => useToolsDialog.getState().openNcc();
export const openCommonDecompilerDialog = () => useToolsDialog.getState().openCommonDecompiler();
export const openAuthDialog = () => useToolsDialog.getState().openAuth();
export const openMultiLangDialog = () => useToolsDialog.getState().openMultiLang();
