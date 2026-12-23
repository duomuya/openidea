/** Host of the yonyou patch tool dialogs (one at a time). */
import { AuthFileDialog } from "./AuthFileDialog";
import { CommonDecompilerDialog } from "./CommonDecompilerDialog";
import { FrontendPatchDialog } from "./FrontendPatchDialog";
import { MultiLangFinderDialog } from "./MultiLangFinderDialog";
import { NccDecompilerDialog } from "./NccDecompilerDialog";
import { useToolsDialog } from "./toolsStore";

export function ToolsDialogsHost() {
  const current = useToolsDialog((s) => s.current);
  if (!current) return null;
  switch (current.kind) {
    case "frontend":
      return <FrontendPatchDialog key={current.id} detectedRoot={current.detectedRoot} />;
    case "ncc":
      return <NccDecompilerDialog key={current.id} />;
    case "commonDecompiler":
      return <CommonDecompilerDialog key={current.id} />;
    case "auth":
      return <AuthFileDialog key={current.id} />;
    case "multiLang":
      return <MultiLangFinderDialog key={current.id} />;
  }
}
