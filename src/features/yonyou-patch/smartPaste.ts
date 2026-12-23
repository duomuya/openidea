/**
 * Smart paste of a Java class: reads Java source from the clipboard, creates the package
 * folders under the selected directory and writes `<Class>.java`
 * (the IntelliJ plugin's SmartPasteJavaClassAction).
 */
import { formatMessage, tx } from "@/platform/i18n";
import { call, commands, type SmartPasteOutcome } from "@/platform/ipc";
import { readClipboardPlainText } from "@/platform/clipboard";
import { ipcPath } from "@/platform/paths";
import { editorService, notifications } from "@/workbench/contributions";
import { ask, confirm, showError } from "@/workbench/messages";
import { showWarning } from "./dialogs";

export async function smartPaste(dirPath: string) {
  const dir = ipcPath(dirPath);
  let text: string;
  try {
    text = await readClipboardPlainText();
  } catch {
    await showError(tx("Paste Failed"), tx("Unable to read the clipboard"));
    return;
  }
  if (!text || !text.trim()) {
    await showWarning(tx("Notice"), tx("The clipboard is empty"));
    return;
  }
  let outcome: SmartPasteOutcome;
  try {
    outcome = await call(commands.patchSmartPaste(dir, text, false));
    if (outcome.kind === "exists") {
      const overwrite = await confirm({
        title: tx("File Exists"),
        message: formatMessage(tx("The file already exists:\n{path}\n\nOverwrite?"), { path: outcome.path }),
        ok: tx("Overwrite"),
      });
      if (!overwrite) return;
      outcome = await call(commands.patchSmartPaste(dir, text, true));
    }
  } catch (e) {
    await showError(tx("Paste Failed"), e instanceof Error ? e.message : String(e));
    return;
  }
  switch (outcome.kind) {
    case "written": {
      const result = await ask({
        title: tx("Pasted"),
        body: formatMessage(tx("Pasted to:\n{path}"), { path: outcome.path }),
        icon: "info",
        cancel: false,
        buttons: [
          { id: "open", label: tx("Locate and Open File") },
          { id: "ok", label: tx("OK"), primary: true },
        ],
      });
      if (result.button === "open") {
        await editorService()
          .openFile(outcome.path, { focus: true })
          .catch((e) => {
            notifications().notify({
              level: "error",
              title: tx("Unable to open the file"),
              body: e instanceof Error ? e.message : String(e),
              group: "tools",
            });
          });
      }
      break;
    }
    case "noPackage":
      await showWarning(
        tx("Notice"),
        tx("No package declaration found in the clipboard.\nMake sure you copied Java source code"),
      );
      break;
    case "noClass":
      await showWarning(tx("Notice"), tx("Unable to parse the class name"));
      break;
  }
}
