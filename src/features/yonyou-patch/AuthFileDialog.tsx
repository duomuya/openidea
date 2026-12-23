/**
 * Generate auth files: aggregates `config/action/*.xml` from the jars under
 * `WEB-INF/lib` and the `WEB-INF/extend` folders of an NCC Home into `AllActions.xml`
 * and `AllActions_.xml` (the IntelliJ plugin's GenerateAuthFileDialog / AuthFileGenerator).
 */
import { useEffect, useRef, useState } from "react";
import { Channel } from "@tauri-apps/api/core";
import { formatMessage, tx } from "@/platform/i18n";
import { call, commands, nextRequestId } from "@/platform/ipc";
import { open as openFileDialog } from "@/platform/dialog";
import { ipcPath } from "@/platform/paths";
import { showError } from "@/workbench/messages";
import { Button, Dialog, Input, Spinner, T } from "@/ui";
import { loadSettings, updateSettings } from "./model";
import { useToolsDialog } from "./toolsStore";
import styles from "./Tools.module.css";

export function AuthFileDialog() {
  const close = useToolsDialog((s) => s.close);
  const [settings] = useState(loadSettings);
  const [home, setHome] = useState(settings.nccHome);
  const [outputDir, setOutputDir] = useState(settings.authOutputDir);
  const [scanInfo, setScanInfo] = useState<{ text: string; ok: boolean }>({ text: "-", ok: true });
  const [log, setLog] = useState<string[]>([]);
  const [running, setRunning] = useState(false);
  const [progressText, setProgressText] = useState("");
  const requestRef = useRef<number | null>(null);

  async function refreshScanInfo(rawHome: string) {
    const trimmed = rawHome.trim();
    if (!trimmed) {
      setScanInfo({ text: "-", ok: true });
      return;
    }
    const result = await call(commands.patchAuthScanDirs(trimmed)).catch(() => null);
    if (!result) {
      setScanInfo({ text: tx("Scan directory unavailable"), ok: false });
      return;
    }
    if (result.length === 0) {
      setScanInfo({ text: tx("No WEB-INF directory found (expected hotwebs/{nccloud|fbip}/WEB-INF)"), ok: false });
    } else {
      setScanInfo({ text: result.join("; "), ok: true });
    }
  }

  useEffect(() => {
    if (home.trim()) void refreshScanInfo(home);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- initial scan hint only
  }, []);

  async function browse(target: "home" | "output") {
    const current = target === "home" ? home : outputDir;
    const picked = await openFileDialog({ directory: true, defaultPath: current || undefined });
    if (typeof picked !== "string") return;
    const path = ipcPath(picked);
    if (target === "home") {
      setHome(path);
      void refreshScanInfo(path);
    } else {
      setOutputDir(path);
    }
  }

  async function start() {
    if (running) return;
    const trimmedHome = home.trim();
    if (!trimmedHome) {
      await showError(tx("Generate Auth File"), tx("Choose the NCC Home root directory."));
      return;
    }
    const out = outputDir.trim() || trimmedHome;
    if (!outputDir.trim()) setOutputDir(out);
    const kind = await call(commands.fsEntryKind(ipcPath(trimmedHome))).catch(() => null);
    if (kind !== "dir") {
      await showError(tx("Generate Auth File"), `${tx("The NCC Home directory does not exist:")}${trimmedHome}`);
      return;
    }
    setRunning(true);
    setProgressText(tx("Scanning..."));
    setLog(["-".repeat(30), `${tx("NCC Home")}: ${trimmedHome}`, `${tx("Output directory")}: ${out}`]);
    const requestId = nextRequestId();
    requestRef.current = requestId;
    const channel = new Channel<string>();
    channel.onmessage = (line) => setLog((prev) => [...prev, line]);
    try {
      const result = await call(commands.patchAuthGenerate(requestId, trimmedHome, out, channel));
      setRunning(false);
      requestRef.current = null;
      setProgressText(tx("Completed"));
      const lines: string[] = [];
      for (const warning of result.warnings) lines.push(`⚠ ${warning}`);
      lines.push("-".repeat(30));
      lines.push(
        formatMessage(tx("Done: merged {files} auth config files, {entries} auth entries"), {
          files: result.actionFileCount,
          entries: result.actionCount,
        }),
      );
      lines.push(`${tx("Output")}: ${result.rawFile}`);
      lines.push(`${tx("Output")}: ${result.urlFile}`);
      setLog((prev) => [...prev, ...lines]);
      updateSettings({ nccHome: trimmedHome, authOutputDir: out });
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      setRunning(false);
      requestRef.current = null;
      setProgressText(tx("Failed"));
      setLog((prev) => [...prev, `✗ ${tx("Generation failed")}: ${message}`]);
      await showError(tx("Generate Auth File Failed"), message);
    }
  }

  function handleClose() {
    if (requestRef.current != null) void commands.cancelRequest(requestRef.current);
    close();
  }

  return (
    <Dialog
      open
      modeless
      title={tx("Generate Auth File")}
      onClose={handleClose}
      width={900}
      maxHeight={760}
      buttons={[{ label: tx("Close"), role: "cancel", onClick: handleClose }]}
    >
      <div className={styles.body}>
        <div className={styles.section}>
          <div className={styles.sectionTitle}>
            <T>Configuration</T>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>NCC Home root</T>
            </span>
            <div className={styles.grow2}>
              <Input
                value={home}
                mono
                onChange={(e) => setHome(e.target.value)}
                onBlur={() => void refreshScanInfo(home)}
              />
            </div>
            <Button variant="secondary" onClick={() => void browse("home")}>
              <T>Browse…</T>
            </Button>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Output directory</T>
            </span>
            <div className={styles.grow2}>
              <Input value={outputDir} mono onChange={(e) => setOutputDir(e.target.value)} />
            </div>
            <Button variant="secondary" onClick={() => void browse("output")}>
              <T>Browse…</T>
            </Button>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Scan directories</T>
            </span>
            <span className={`${styles.status} ${scanInfo.ok ? styles.ok : styles.warn}`}>{scanInfo.text}</span>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Note</T>
            </span>
            <span className={styles.hint}>
              <T>
                Aggregates config/action auth files from the jars under WEB-INF/lib and the extend folders, writing
                AllActions.xml (raw) and AllActions_.xml (with URLs) in UTF-8.
              </T>
            </span>
          </div>
        </div>

        <div className={styles.section}>
          <div className={styles.sectionTitle}>
            <T>Run Log</T>
          </div>
          <textarea className={styles.log} readOnly value={log.join("\n")} aria-label={tx("Run log")} />
          <div className={styles.indeterminate}>
            {running ? <Spinner size={12} /> : null}
            <span>{progressText || tx("Ready")}</span>
          </div>
        </div>

        <div className={styles.buttonRow}>
          <Button variant="primary" disabled={running} onClick={() => void start()}>
            <T>Start Generating</T>
          </Button>
          <Button variant="secondary" disabled={running} onClick={() => setLog([])}>
            <T>Clear Log</T>
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
