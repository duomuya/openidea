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

function compileFile(file: string): Promise<BuildResult> {
  const channel = new Channel<BuildEvent>();
  channel.onmessage = () => undefined;
  return call(commands.buildCompileFile(file, nextRequestId(), [], channel));
}

/**
 * Recompiles the selected Java files in place (as Build › Recompile does) and opens
 * the export dialog. A failed compile still opens it: the table shows which classes
 * are missing, and the user may export the previous build output.
 */
export async function recompileAndOpen(kind: PatchKind, paths: string[]) {
  let plan: PatchPlan;
  try {
    plan = await call(commands.patchPlan(kind, paths));
  } catch (e) {
    notifications().notify({
      level: "error",
      title: tx("Patch export failed"),
      body: tx(e instanceof Error ? e.message : String(e)),
      group: "tools",
    });
    return;
  }
  const javaFiles = plan.rows.filter((row) => row.fileName.toLowerCase().endsWith(".java")).map((row) => row.path);
  let failures = 0;
  for (const file of javaFiles) {
    try {
      // oxlint-disable-next-line no-await-in-loop -- javac writes the module's class files; one at a time keeps output and errors in order
      const result = await compileFile(file);
      if (!result.success) failures += 1;
    } catch {
      failures += 1;
    }
  }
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
