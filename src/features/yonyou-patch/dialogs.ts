/** IDEA-style message dialogs used by the yonyou patch tools. */
import { tx } from "@/platform/i18n";
import { ask } from "@/workbench/messages";

/** Info dialog with one OK button. */
export async function showInfo(title: string, body: string): Promise<void> {
  await ask({
    title,
    body,
    icon: "info",
    cancel: false,
    buttons: [{ id: "ok", label: tx("OK"), primary: true }],
  });
}

/** Warning dialog with one OK button. */
export async function showWarning(title: string, body: string): Promise<void> {
  await ask({
    title,
    body,
    icon: "warning",
    cancel: false,
    buttons: [{ id: "ok", label: tx("OK"), primary: true }],
  });
}
