/**
 * The incremental-compile progress dialog of "Recompile and Export iDOC Patch…":
 * shows how many Java files are compiled so far and the file being compiled.
 * Closing it cancels the compile — the export dialog opens only after the compile
 * finishes.
 */
import { formatMessage, tx } from "@/platform/i18n";
import { Dialog, ProgressBar } from "@/ui";
import { useCompileProgress } from "./store";
import styles from "./YonyouPatch.module.css";

function baseName(path: string): string {
  const index = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return index >= 0 ? path.slice(index + 1) : path;
}

export function CompileProgressHost() {
  const progress = useCompileProgress((s) => s.progress);
  const cancel = useCompileProgress((s) => s.cancel);
  if (!progress) return null;
  const { phase, done, total, file } = progress;
  const compiling = phase === "compile";
  return (
    <Dialog
      open
      title={tx("Recompiling")}
      onClose={cancel}
      width={460}
      buttons={[{ label: tx("Cancel"), role: "cancel", onClick: cancel }]}
    >
      <div className={styles.progress}>
        <div className={styles.progressSummary}>
          {compiling ? formatMessage(tx("Compiling {done} of {total} files"), { done, total }) : tx("Preparing…")}
        </div>
        <ProgressBar value={compiling && total > 0 ? done / total : null} aria-label={tx("Compile progress")} />
        {compiling && file ? <div className={styles.progressFile}>{baseName(file)}</div> : null}
      </div>
    </Dialog>
  );
}
