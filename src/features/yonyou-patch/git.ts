/** Export from commits selected in the Git Log context menu. */
import { formatMessage, tx } from "@/platform/i18n";
import { call, commands, type PatchKind } from "@/platform/ipc";
import { ipcPath } from "@/platform/paths";
import { useProject } from "@/platform/project";
import { notifications, type CommitMenuTarget } from "@/workbench/contributions";
import { confirm } from "@/workbench/messages";
import { openPatchDialog } from "./store";

export const COMMIT_WARNING_THRESHOLD = 10;

/** Reads the commit list an action got from the Git Log menu. */
export function commitTargets(arg: unknown): CommitMenuTarget[] {
  if (!Array.isArray(arg)) return [];
  const out: CommitMenuTarget[] = [];
  for (const item of arg as unknown[]) {
    if (!item || typeof item !== "object") continue;
    const { id, repo } = item as { id?: unknown; repo?: unknown };
    if (typeof id !== "string" || !id) continue;
    out.push({ id, repo: typeof repo === "string" ? repo : null });
  }
  return out;
}

/** Every file the selected commits changed that still exists in the working tree. */
async function commitFiles(commits: readonly CommitMenuTarget[]): Promise<string[]> {
  const fallback = useProject.getState().project?.root ?? "";
  const out: string[] = [];
  const seen = new Set<string>();
  for (const commit of commits) {
    const repo = ipcPath(commit.repo ?? fallback);
    if (!repo) continue;
    // oxlint-disable-next-line no-await-in-loop -- one IPC per commit keeps the order stable and errors attributable
    const changes = await call(commands.vcsCommitFiles(repo, commit.id));
    for (const change of changes) {
      if (change.kind === "deleted") continue;
      const path = ipcPath(`${repo.replace(/\/$/, "")}/${change.path.replace(/^\/+/, "")}`);
      if (seen.has(path)) continue;
      // oxlint-disable-next-line no-await-in-loop
      const kind = await call(commands.fsEntryKind(path)).catch(() => null);
      if (kind !== "file") continue;
      seen.add(path);
      out.push(path);
    }
  }
  return out;
}

export async function exportFromGit(kind: PatchKind, commits: readonly CommitMenuTarget[]) {
  if (!commits.length) {
    notifications().notify({
      level: "info",
      title: tx("Select commits in Git Log first"),
      group: "tools",
      key: "yonyouPatch.noCommits",
    });
    return;
  }
  if (commits.length > COMMIT_WARNING_THRESHOLD) {
    const proceed = await confirm({
      title: tx("Many commits selected"),
      message: formatMessage(
        tx("You selected {count} commits (more than {limit}). Processing them may be slow. Continue?"),
        { count: commits.length, limit: COMMIT_WARNING_THRESHOLD },
      ),
      ok: tx("Continue"),
    });
    if (!proceed) return;
  }
  let files: string[];
  try {
    files = await commitFiles(commits);
  } catch (e) {
    notifications().notify({
      level: "error",
      title: tx("Patch export failed"),
      body: tx(e instanceof Error ? e.message : String(e)),
      group: "tools",
    });
    return;
  }
  if (!files.length) {
    notifications().notify({
      level: "info",
      title: tx("The selected commits have no changed files"),
      group: "tools",
      key: "yonyouPatch.noCommitFiles",
    });
    return;
  }
  openPatchDialog(kind, files);
}
