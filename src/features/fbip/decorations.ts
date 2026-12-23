/**
 * The project root's FBIP identity: a project whose root holds
 * `META-INF/module.xml` is an FBIP project, and its row in the Project view gets
 * the `package` icon (FileDecoration overrides the default `module` glyph).
 */
import { tx } from "@/platform/i18n";
import { call, commands, isTauri, onIdeEvent } from "@/platform/ipc";
import { useProject } from "@/platform/project";
import { setFileDecorations, type FileDecoration } from "@/workbench/contributions";

const PROVIDER = "fbip";
const MARKER = "META-INF/module.xml";

async function decorationsFor(root: string): Promise<Map<string, FileDecoration>> {
  const map = new Map<string, FileDecoration>();
  try {
    const kind = await call(commands.fsEntryKind(`${root}/${MARKER}`));
    if (kind === "file") {
      map.set(root, { icon: "package", tooltip: tx("FBIP project") });
    }
  } catch {
    // No marker (or unreadable): the root keeps its default icon.
  }
  return map;
}

/** Re-reads the marker; called on open, on `META-INF` changes and after a conversion. */
export async function refreshFbipDecoration(): Promise<void> {
  const root = useProject.getState().project?.root;
  if (!root || !isTauri()) return;
  setFileDecorations(PROVIDER, await decorationsFor(root));
}

export function initFbipDecorations(): () => void {
  if (!isTauri()) return () => {};
  let timer: ReturnType<typeof setTimeout> | undefined;
  const stopEvents = onIdeEvent("fsChanged", (e) => {
    const root = useProject.getState().project?.root;
    if (!root) return;
    const paths = [...e.created, ...e.modified, ...e.removed];
    if (!paths.some((p) => p === root || p.startsWith(`${root}/META-INF/`))) return;
    clearTimeout(timer);
    timer = setTimeout(() => void refreshFbipDecoration(), 100);
  });
  const stopProject = useProject.subscribe((s, prev) => {
    if (s.project?.root !== prev.project?.root) void refreshFbipDecoration();
  });
  void refreshFbipDecoration();
  return () => {
    stopEvents();
    stopProject();
    clearTimeout(timer);
    setFileDecorations(PROVIDER, new Map());
  };
}
