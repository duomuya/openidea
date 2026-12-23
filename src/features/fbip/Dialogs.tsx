/** Hosts whichever FBIP dialog the store points at (one overlay for all of them). */
import { HomeConfigDialog } from "./HomeConfigDialog";
import { NamePromptDialog } from "./NamePromptDialog";
import { NccPatchDialog } from "./NccPatchDialog";
import { useFbipDialog } from "./store";

export function FbipDialogHost() {
  const current = useFbipDialog((s) => s.current);
  if (!current) return null;
  return (
    <div key={current.id}>
      {current.kind === "home" ? <HomeConfigDialog /> : null}
      {current.kind === "patch" ? <NccPatchDialog /> : null}
      {current.kind === "createModule" || current.kind === "createComponent" ? <NamePromptDialog /> : null}
    </div>
  );
}
