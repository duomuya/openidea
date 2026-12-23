/**
 * Common decompiler: single jar, directory scan (class + jar) or Spring Boot project restore
 * (the IntelliJ plugin's CommonDecompilerDialog / CommonDecompileService).
 */
import { useRef, useState } from "react";
import { Channel } from "@tauri-apps/api/core";
import { formatMessage, tx } from "@/platform/i18n";
import { call, commands, nextRequestId, type DecompileMode, type DecompileResult } from "@/platform/ipc";
import { open as openFileDialog } from "@/platform/dialog";
import { ipcPath } from "@/platform/paths";
import { showError } from "@/workbench/messages";
import { Button, Dialog, Input, Select, T } from "@/ui";
import { showInfo } from "./dialogs";
import { useToolsDialog } from "./toolsStore";
import styles from "./Tools.module.css";

function baseName(path: string): string {
  const normalized = path.replace(/\\/g, "/");
  const name = normalized.split("/").pop() ?? "";
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(0, dot) : name;
}

function siblingDir(file: string, suffix: string): string {
  const normalized = ipcPath(file);
  const index = normalized.lastIndexOf("/");
  const dir = index > 0 ? normalized.slice(0, index) : "";
  const base = baseName(normalized);
  return dir ? `${dir}/${base}${suffix}` : `${base}${suffix}`;
}

function resultSummary(result: DecompileResult, output: string): string {
  const lines: string[] = ["", tx("=== Completed ===")];
  if (result.mainClass) lines.push(`${tx("Main class")}: ${result.mainClass}`);
  lines.push(
    formatMessage(tx("Classes: {total} (success {success}, failed {failed})"), {
      total: result.classCount,
      success: result.successCount,
      failed: result.failCount,
    }),
  );
  if (result.resourceCount > 0) lines.push(`${tx("Config files")}: ${result.resourceCount}`);
  if (result.libCount > 0) lines.push(`${tx("Library jars")}: ${result.libCount}`);
  if (result.jarCount > 0) lines.push(`${tx("Processed jars")}: ${result.jarCount}`);
  lines.push(`${tx("Output")}: ${output}`);
  return lines.join("\n");
}

export function CommonDecompilerDialog() {
  const close = useToolsDialog((s) => s.close);
  const [mode, setMode] = useState<DecompileMode>("singleJar");
  const [jar, setJar] = useState("");
  const [jarOut, setJarOut] = useState("");
  const [scanDir, setScanDir] = useState("");
  const [scanOut, setScanOut] = useState("");
  const [sbArchive, setSbArchive] = useState("");
  const [sbOut, setSbOut] = useState("");
  const [running, setRunning] = useState(false);
  const [log, setLog] = useState<string[]>([]);
  const [error, setError] = useState<string | null>(null);
  const requestRef = useRef<number | null>(null);

  const modeOptions = [
    { value: "singleJar" as const, label: tx("Single jar decompile") },
    { value: "scanDir" as const, label: tx("Directory scan (class + jar)") },
    { value: "springBoot" as const, label: tx("Spring Boot project restore") },
  ];
  const modeLabel = modeOptions.find((option) => option.value === mode)?.label ?? mode;

  async function browseJar() {
    const picked = await openFileDialog({
      multiple: false,
      title: tx("Select jar / war file"),
      defaultPath: jar || undefined,
    });
    if (typeof picked !== "string") return;
    const path = ipcPath(picked);
    setJar(path);
    setJarOut(siblingDir(path, "_sourcecode"));
  }

  async function browseArchive() {
    const picked = await openFileDialog({
      multiple: false,
      title: tx("Select jar / war file"),
      defaultPath: sbArchive || undefined,
    });
    if (typeof picked !== "string") return;
    const path = ipcPath(picked);
    setSbArchive(path);
    setSbOut(siblingDir(path, "_idea"));
  }

  async function browseDir(current: string, set: (value: string) => void) {
    const picked = await openFileDialog({ directory: true, defaultPath: current || undefined });
    if (typeof picked === "string") set(ipcPath(picked));
  }

  async function start() {
    if (running) return;
    setError(null);
    const input = mode === "singleJar" ? jar.trim() : mode === "scanDir" ? scanDir.trim() : sbArchive.trim();
    const output = mode === "singleJar" ? jarOut.trim() : mode === "scanDir" ? scanOut.trim() : sbOut.trim();
    if (!input) {
      setError(tx("Select an input file or directory."));
      return;
    }
    if (!output) {
      setError(tx("Select an output directory."));
      return;
    }
    setRunning(true);
    setLog([
      tx("=== Common Decompiler ==="),
      `${tx("Mode")}: ${modeLabel}`,
      `${tx("Input")}: ${input}`,
      `${tx("Output")}: ${output}`,
      "=====================",
    ]);
    const requestId = nextRequestId();
    requestRef.current = requestId;
    const channel = new Channel<string>();
    channel.onmessage = (line) => setLog((prev) => [...prev, line]);
    try {
      const result = await call(commands.patchDecompileRun(requestId, mode, input, output, channel));
      setRunning(false);
      requestRef.current = null;
      const summary = resultSummary(result, output);
      setLog((prev) => [...prev, ...summary.split("\n")]);
      await showInfo(tx("Decompile Complete"), `${tx("Decompilation complete!")}\n${summary}`);
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      setRunning(false);
      requestRef.current = null;
      setError(message);
      setLog((prev) => [...prev, `${tx("Failed")}: ${message}`]);
      await showError(tx("Decompile Failed"), message);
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
      title={tx("Common Decompiler")}
      onClose={handleClose}
      width={900}
      maxHeight={760}
      buttons={[{ label: tx("Close"), role: "cancel", onClick: handleClose }]}
    >
      <div className={styles.body}>
        <div className={styles.section}>
          <div className={styles.sectionTitle}>
            <T>Decompile mode</T>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Mode</T>
            </span>
            <div className={styles.grow2}>
              <Select value={mode} options={modeOptions} onChange={setMode} aria-label={tx("Mode")} />
            </div>
          </div>
        </div>

        {mode === "singleJar" && (
          <div className={styles.section}>
            <div className={styles.sectionTitle}>
              <T>Single jar</T>
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Jar file</T>
              </span>
              <div className={styles.grow2}>
                <Input value={jar} mono onChange={(e) => setJar(e.target.value)} />
              </div>
              <Button variant="secondary" onClick={() => void browseJar()}>
                <T>Browse…</T>
              </Button>
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Output directory</T>
              </span>
              <div className={styles.grow2}>
                <Input value={jarOut} mono onChange={(e) => setJarOut(e.target.value)} />
              </div>
              <Button variant="secondary" onClick={() => void browseDir(jarOut, setJarOut)}>
                <T>Browse…</T>
              </Button>
            </div>
          </div>
        )}

        {mode === "scanDir" && (
          <div className={styles.section}>
            <div className={styles.sectionTitle}>
              <T>Directory scan</T>
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Source directory</T>
              </span>
              <div className={styles.grow2}>
                <Input value={scanDir} mono onChange={(e) => setScanDir(e.target.value)} />
              </div>
              <Button variant="secondary" onClick={() => void browseDir(scanDir, setScanDir)}>
                <T>Browse…</T>
              </Button>
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Output directory</T>
              </span>
              <div className={styles.grow2}>
                <Input value={scanOut} mono onChange={(e) => setScanOut(e.target.value)} />
              </div>
              <Button variant="secondary" onClick={() => void browseDir(scanOut, setScanOut)}>
                <T>Browse…</T>
              </Button>
            </div>
            <span className={styles.hint}>
              <T>
                Recursively scans .class and .jar files and writes them under the output directory keeping the folder
                layout.
              </T>
            </span>
          </div>
        )}

        {mode === "springBoot" && (
          <div className={styles.section}>
            <div className={styles.sectionTitle}>
              <T>Spring Boot project restore</T>
            </div>
            <div className={styles.row}>
              <span className={styles.label}>jar / war</span>
              <div className={styles.grow2}>
                <Input value={sbArchive} mono onChange={(e) => setSbArchive(e.target.value)} />
              </div>
              <Button variant="secondary" onClick={() => void browseArchive()}>
                <T>Browse…</T>
              </Button>
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Project directory</T>
              </span>
              <div className={styles.grow2}>
                <Input value={sbOut} mono onChange={(e) => setSbOut(e.target.value)} />
              </div>
              <Button variant="secondary" onClick={() => void browseDir(sbOut, setSbOut)}>
                <T>Browse…</T>
              </Button>
            </div>
            <span className={styles.hint}>
              <T>
                Detects BOOT-INF (jar) / WEB-INF (war) and generates src/main/java, src/main/resources, lib and pom.xml.
              </T>
            </span>
          </div>
        )}

        <div className={styles.section}>
          <div className={styles.sectionTitle}>
            <T>Progress</T>
          </div>
          <textarea className={styles.log} readOnly value={log.join("\n")} aria-label={tx("Log")} />
          {error && (
            <div className={styles.errorBox} role="alert">
              {error}
            </div>
          )}
        </div>
        <div className={styles.buttonRow}>
          <Button variant="primary" disabled={running} onClick={() => void start()}>
            <T>Start Decompiling</T>
          </Button>
          <Button variant="secondary" disabled={running} onClick={() => setLog([])}>
            <T>Clear Log</T>
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
