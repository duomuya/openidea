/**
 * iDOC front-end patch dialog: runs the front-end project's npm build command and zips
 * `build/` as `YGD_{time}_前端补丁_....zip`.
 */
import { useEffect, useMemo, useRef, useState } from "react";
import { Channel } from "@tauri-apps/api/core";
import { formatMessage, tx } from "@/platform/i18n";
import { call, commands, nextRequestId, type FrontendInfo } from "@/platform/ipc";
import { open as openFileDialog } from "@/platform/dialog";
import { openDirectory, openWithSystemApp } from "@/platform/fileManager";
import { ipcPath } from "@/platform/paths";
import { ask } from "@/workbench/messages";
import { Button, Dialog, Input, Select, Spinner, T } from "@/ui";
import { frontendFolderName, loadSettings, updateSettings } from "./model";
import { useToolsDialog } from "./toolsStore";
import styles from "./Tools.module.css";

const CUSTOM = "__custom__";

function directoryOf(path: string): string {
  const normalized = path.replace(/\\/g, "/");
  const index = normalized.lastIndexOf("/");
  return index > 0 ? normalized.slice(0, index) : normalized;
}

export function FrontendPatchDialog({ detectedRoot }: { detectedRoot: string }) {
  const close = useToolsDialog((s) => s.close);
  const [settings] = useState(loadSettings);
  const [root, setRoot] = useState(settings.frontendRoot || detectedRoot);
  const [info, setInfo] = useState<FrontendInfo | null>(null);
  const [selectedCommand, setSelectedCommand] = useState(
    settings.frontendCommandType === "custom" ? CUSTOM : settings.frontendCommandValue,
  );
  const [customCommand, setCustomCommand] = useState(settings.frontendCustomCommand || "npm run build");
  const [jira, setJira] = useState(settings.frontendJira);
  const [remark, setRemark] = useState(settings.frontendRemark);
  const [developer, setDeveloper] = useState(settings.frontendDeveloper || settings.developer);
  const [version, setVersion] = useState(settings.frontendVersion || "v1.0");
  const [exportDir, setExportDir] = useState(settings.frontendExportDir || settings.frontendRoot || detectedRoot || "");
  const [log, setLog] = useState<string[]>([]);
  const [running, setRunning] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const requestRef = useRef<number | null>(null);
  const initialCommand = useRef({ type: settings.frontendCommandType, value: settings.frontendCommandValue });

  useEffect(() => {
    let live = true;
    const trimmed = root.trim();
    if (!trimmed) return;
    void call(commands.patchFrontendInfo(trimmed))
      .then((next) => live && setInfo(next))
      .catch(() => live && setInfo(null));
    return () => {
      live = false;
    };
  }, [root]);
  // An empty root has no info: derived here instead of set from the effect.
  const shownInfo = root.trim() ? info : null;

  const scriptItems = useMemo(() => {
    const keys = shownInfo?.scripts ?? [];
    const items = keys.length > 0 ? keys.map((key) => `npm run ${key}`) : ["npm run build"];
    return [...items, CUSTOM];
  }, [shownInfo]);

  useEffect(() => {
    setSelectedCommand((current) => {
      if (scriptItems.includes(current)) return current;
      const initial = initialCommand.current;
      if (initial.type !== "custom" && initial.value && scriptItems.includes(initial.value)) return initial.value;
      return scriptItems[0] ?? "";
    });
  }, [scriptItems]);

  const isCustom = selectedCommand === CUSTOM;
  const nodeModulesText = !root.trim()
    ? tx("⚠ No front-end project root configured")
    : shownInfo?.hasNodeModules
      ? tx("✓ node_modules detected")
      : tx("⚠ node_modules not found; npm install will run before packaging");
  const [today] = useState(() => new Date());
  const preview = frontendFolderName(
    { version: version.trim(), jira: jira.trim(), remark: remark.trim(), developer: developer.trim() },
    today,
  );

  async function browseRoot() {
    const picked = await openFileDialog({ directory: true, defaultPath: root || detectedRoot || undefined });
    if (typeof picked === "string") setRoot(ipcPath(picked));
  }

  async function browseExportDir() {
    const picked = await openFileDialog({ directory: true, defaultPath: exportDir || root || undefined });
    if (typeof picked === "string") setExportDir(ipcPath(picked));
  }

  async function start() {
    if (running) return;
    setError(null);
    const trimmedRoot = root.trim();
    if (!trimmedRoot) {
      setError(tx("Configure the front-end project root first"));
      return;
    }
    const kind = await call(commands.fsEntryKind(ipcPath(trimmedRoot))).catch(() => null);
    if (kind !== "dir") {
      setError(`${tx("The front-end project root does not exist:")}\n${trimmedRoot}`);
      return;
    }
    const fresh = await call(commands.patchFrontendInfo(trimmedRoot)).catch(() => null);
    if (fresh) setInfo(fresh);
    if (!fresh?.hasPackageJson) {
      setError(`${tx("The front-end project root has no package.json:")}\n${trimmedRoot}`);
      return;
    }
    const command = isCustom ? customCommand.trim() : selectedCommand;
    if (!command) {
      setError(tx("The build command is empty"));
      return;
    }
    updateSettings({
      frontendRoot: trimmedRoot,
      frontendCommandType: isCustom ? "custom" : "predefined",
      frontendCommandValue: isCustom ? settings.frontendCommandValue : selectedCommand,
      frontendCustomCommand: customCommand.trim(),
      frontendJira: jira.trim(),
      frontendRemark: remark.trim(),
      frontendDeveloper: developer.trim(),
      frontendVersion: version.trim(),
      frontendExportDir: exportDir.trim(),
      developer: developer.trim(),
    });
    setRunning(true);
    setLog([]);
    const requestId = nextRequestId();
    requestRef.current = requestId;
    const channel = new Channel<string>();
    channel.onmessage = (line) => setLog((prev) => (prev.length > 500 ? [...prev.slice(-400), line] : [...prev, line]));
    try {
      const result = await call(
        commands.patchFrontendExport(
          requestId,
          {
            root: trimmedRoot,
            command,
            exportDir: exportDir.trim(),
            name: { version: version.trim(), jira: jira.trim(), remark: remark.trim(), developer: developer.trim() },
          },
          channel,
        ),
      );
      setRunning(false);
      requestRef.current = null;
      close();
      const choice = await ask({
        title: tx("Packaging Complete"),
        body: formatMessage(tx("Front-end patch packaged:\n{path}"), { path: result.zipPath }),
        icon: "info",
        cancel: false,
        buttons: [
          { id: "open", label: tx("Open Patch") },
          { id: "dir", label: tx("Open Patch Folder") },
          { id: "ok", label: tx("OK"), primary: true },
        ],
      });
      if (choice.button === "open") void openWithSystemApp(result.zipPath);
      // `openWithSystemApp` requires a file and `revealInFileManager` opens a directory's
      // parent: navigate into the export folder instead.
      else if (choice.button === "dir") void openDirectory(directoryOf(result.zipPath));
    } catch (e) {
      setRunning(false);
      requestRef.current = null;
      setError(e instanceof Error ? e.message : String(e));
    }
  }

  function handleClose() {
    if (requestRef.current != null) void commands.cancelRequest(requestRef.current);
    close();
  }

  return (
    <Dialog
      open
      title={tx("Export iDOC Front-end Patch")}
      onClose={handleClose}
      width={760}
      maxHeight={780}
      buttons={[
        { label: tx("Start Packaging"), role: "default", disabled: running, onClick: () => void start() },
        { label: tx("Cancel"), role: "cancel", onClick: handleClose },
      ]}
    >
      <div className={styles.body}>
        <div className={styles.section}>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Front-end project root</T>
            </span>
            <div className={styles.grow}>
              <Input
                value={root}
                mono
                title={tx("Front-end project root (contains package.json)")}
                onChange={(e) => setRoot(e.target.value)}
              />
            </div>
            <Button variant="secondary" onClick={() => void browseRoot()}>
              <T>Browse…</T>
            </Button>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Build command</T>
            </span>
            <div className={styles.grow}>
              <Select
                value={selectedCommand}
                options={scriptItems.map((value) => ({
                  value,
                  label: value === CUSTOM ? tx("Custom command") : value,
                }))}
                onChange={setSelectedCommand}
                aria-label={tx("Build command")}
              />
            </div>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Custom command</T>
            </span>
            <div className={styles.grow}>
              <Input
                value={customCommand}
                disabled={!isCustom}
                mono
                title={tx("Enabled when Custom command is selected")}
                onChange={(e) => setCustomCommand(e.target.value)}
              />
            </div>
          </div>
          <div className={styles.row}>
            <span
              className={
                root.trim() && info?.hasNodeModules
                  ? `${styles.status} ${styles.ok}`
                  : `${styles.status} ${styles.warn}`
              }
            >
              {nodeModulesText}
            </span>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>JIRA</T>
            </span>
            <div className={styles.grow}>
              <Input value={jira} onChange={(e) => setJira(e.target.value)} />
            </div>
            <span className={styles.labelSmall}>
              <T>Remark</T>
            </span>
            <div className={styles.grow}>
              <Input value={remark} onChange={(e) => setRemark(e.target.value)} />
            </div>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Developer</T>
            </span>
            <div className={styles.grow}>
              <Input value={developer} onChange={(e) => setDeveloper(e.target.value)} />
            </div>
            <span className={styles.labelSmall}>
              <T>Version</T>
            </span>
            <div className={styles.grow}>
              <Input value={version} onChange={(e) => setVersion(e.target.value)} />
            </div>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Export directory</T>
            </span>
            <div className={styles.grow}>
              <Input value={exportDir} mono onChange={(e) => setExportDir(e.target.value)} />
            </div>
            <Button variant="secondary" onClick={() => void browseExportDir()}>
              <T>Browse…</T>
            </Button>
          </div>
          <div className={styles.preview}>
            <span className={styles.hint}>
              <T>Patch name preview</T>:
            </span>
            <code>{preview}</code>
          </div>
        </div>
        {(running || log.length > 0) && (
          <div className={styles.section}>
            <div className={styles.sectionTitle}>
              <T>Progress</T>
              {running && <Spinner size={12} className={styles.progressText} />}
            </div>
            <textarea className={styles.log} readOnly value={log.join("\n")} aria-label={tx("Build output")} />
          </div>
        )}
        {error && (
          <div className={styles.errorBox} role="alert">
            {error}
          </div>
        )}
      </div>
    </Dialog>
  );
}
