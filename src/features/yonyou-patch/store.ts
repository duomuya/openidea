/** Yonyou patch dialogs: the open request, and the Recompile-then-export action's compile step. */
import { Channel } from "@tauri-apps/api/core";
import { create } from "zustand";
import { formatMessage, tx } from "@/platform/i18n";
import { confirm } from "@/workbench/messages";
import {
  call,
  commands,
  nextRequestId,
  type BuildEvent,
  type BuildResult,
  type PatchKind,
  type PatchPlan,
} from "@/platform/ipc";
import { notifications } from "@/workbench/contributions";

export interface PatchDialogRequest {
  kind: PatchKind;
  paths: string[];
  /** Bumped per open, so a reopened dialog starts from a fresh plan. */
  id: number;
}

interface PatchDialogState {
  request: PatchDialogRequest | null;
  open(kind: PatchKind, paths: string[]): void;
  close(): void;
}

let nextId = 1;

export const usePatchDialog = create<PatchDialogState>((set) => ({
  request: null,
  open: (kind, paths) => set({ request: { kind, paths, id: nextId++ } }),
  close: () => set({ request: null }),
}));

export function openPatchDialog(kind: PatchKind, paths: string[]) {
  usePatchDialog.getState().open(kind, [...new Set(paths)]);
}

/** The Recompile-and-export action's progress, shown in a closable dialog while it
 * compiles. The export dialog opens only after the compile finishes (or is cancelled). */
export interface CompileProgress {
  /** `plan` while the patch plan is being computed, `compile` while compiling. */
  phase: "plan" | "compile";
  /** Files compiled so far (`compile` phase). */
  done: number;
  /** Java files to compile (`compile` phase). */
  total: number;
  /** The file being compiled (`compile` phase). */
  file: string;
}

interface CompileProgressState {
  progress: CompileProgress | null;
  /** Set when the dialog is closed: hides it at once and stops the loop at the next file. */
  cancelled: boolean;
  show(progress: CompileProgress): void;
  update(patch: Partial<CompileProgress>): void;
  hide(): void;
  cancel(): void;
}

export const useCompileProgress = create<CompileProgressState>((set) => ({
  progress: null,
  cancelled: false,
  show: (progress) => set({ progress, cancelled: false }),
  update: (patch) => set((s) => (s.progress ? { progress: { ...s.progress, ...patch } } : {})),
  hide: () => set({ progress: null }),
  cancel: () => set({ progress: null, cancelled: true }),
}));

function compileFile(file: string): Promise<BuildResult> {
  const channel = new Channel<BuildEvent>();
  channel.onmessage = () => undefined;
  return call(commands.buildCompileFile(file, nextRequestId(), [], channel));
}

/**
 * Recompiles the selected Java files in place (as Build › Recompile does) and opens
 * the export dialog. A closable progress dialog shows the compile while it runs; closing
 * it cancels the compile and no export dialog opens. A failed compile still opens the
 * export dialog: the table shows which classes are missing, and the user may export the
 * previous build output.
 */
export async function recompileAndOpen(kind: PatchKind, paths: string[]) {
  const progress = useCompileProgress.getState();
  progress.show({ phase: "plan", done: 0, total: 0, file: "" });
  let plan: PatchPlan;
  try {
    plan = await call(commands.patchPlan(kind, paths));
  } catch (e) {
    progress.hide();
    notifications().notify({
      level: "error",
      title: tx("Patch export failed"),
      body: tx(e instanceof Error ? e.message : String(e)),
      group: "tools",
    });
    return;
  }
  if (useCompileProgress.getState().cancelled) return;
  const javaFiles = plan.rows.filter((row) => row.fileName.toLowerCase().endsWith(".java")).map((row) => row.path);
  progress.update({ phase: "compile", done: 0, total: javaFiles.length, file: javaFiles[0] ?? "" });
  let failures = 0;
  for (const [index, file] of javaFiles.entries()) {
    // Closing the progress dialog stops the compile: the file already compiling finishes
    // (javac cannot be interrupted), the rest are skipped and no export dialog opens.
    if (useCompileProgress.getState().cancelled) break;
    progress.update({ done: index, file });
    try {
      // oxlint-disable-next-line no-await-in-loop -- javac writes the module's class files; one at a time keeps output and errors in order
      const result = await compileFile(file);
      if (!result.success) failures += 1;
    } catch {
      failures += 1;
    }
    progress.update({ done: index + 1 });
  }
  progress.hide();
  if (useCompileProgress.getState().cancelled) return;
  if (failures > 0) {
    const proceed = await confirm({
      title: tx("Compile Failed"),
      message: formatMessage(tx("Incremental compile failed ({count} errors).\nContinue with the old class files?"), {
        count: failures,
      }),
      ok: tx("Continue"),
    });
    if (!proceed) return;
  }
  openPatchDialog(kind, paths);
}
