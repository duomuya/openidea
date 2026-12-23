/**
 * The name prompt of the FBIP scaffolding actions (the plugin's input dialog of
 * `ModuleUtil.createNCCModule` / `createNCCComponent`): one field, then the command.
 */
import { useState } from "react";
import { formatMessage, tx } from "@/platform/i18n";
import { call, commands } from "@/platform/ipc";
import { notifications } from "@/workbench/contributions";
import { Dialog, Input, T } from "@/ui";
import { markModuleSourceRoots } from "./model";
import { useFbipDialog } from "./store";
import styles from "./Fbip.module.css";

export function NamePromptDialog() {
  const current = useFbipDialog((s) => s.current);
  const close = useFbipDialog((s) => s.close);
  const isModule = current?.kind === "createModule";
  const modulePath = current?.kind === "createComponent" ? (current.paths[0] ?? "") : "";
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const title = isModule ? tx("Create FBIP Project") : tx("Create FBIP Component");

  async function create() {
    if (busy) return;
    const trimmed = name.trim();
    if (!trimmed) {
      setError(tx("Enter a name."));
      return;
    }
    if (!isModule && !modulePath) {
      setError(tx("Select the module directory in the Project view first."));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const result = isModule
        ? await call(commands.fbipCreateModule(trimmed))
        : await call(commands.fbipCreateComponent(modulePath, trimmed));
      await markModuleSourceRoots(result.path);
      notifications().notify({
        level: "info",
        title: formatMessage(tx("Created {count} files under {path}"), {
          count: result.created.length,
          path: result.path,
        }),
        group: "fbip",
        key: "fbip.scaffold",
      });
      close();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog
      open
      modeless
      title={title}
      onClose={close}
      width={520}
      buttons={[
        { label: tx("Create"), role: "default", onClick: () => void create() },
        { label: tx("Cancel"), role: "cancel", onClick: close },
      ]}
    >
      <div className={styles.body}>
        <div className={styles.row}>
          <span className={styles.label}>
            <T>Name</T>
          </span>
          <div className={styles.grow2}>
            <Input
              value={name}
              mono
              autoFocus
              aria-label={tx("Name")}
              placeholder={isModule ? "module name" : "component name"}
              onChange={(e) => {
                setName(e.target.value);
                setError(null);
              }}
              onKeyDown={(e) => {
                if (e.key === "Enter") void create();
              }}
            />
          </div>
        </div>
        {!isModule && modulePath ? <div className={styles.muted}>{modulePath}</div> : null}
        {error ? <div className={styles.errorBox}>{error}</div> : null}
      </div>
    </Dialog>
  );
}
