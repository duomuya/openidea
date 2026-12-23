/**
 * NCC decompiler tool: scans an NCC Home (modules / hotwebs / external) and decompiles
 * every jar and class directory into `{output}/{home}_sourcecode`, with a class index and
 * error log (the IntelliJ plugin's NccDecompilerDialog).
 */
import { useEffect, useRef, useState } from "react";
import { Channel } from "@tauri-apps/api/core";
import { formatMessage, tx } from "@/platform/i18n";
import {
  call,
  commands,
  nextRequestId,
  type DecompileStats,
  type NccEvent,
  type NccInfo,
  type NccSummary,
} from "@/platform/ipc";
import { open as openFileDialog } from "@/platform/dialog";
import { ipcPath } from "@/platform/paths";
import { Button, Checkbox, Dialog, Input, T } from "@/ui";
import { showInfo } from "./dialogs";
import { loadSettings, updateSettings } from "./model";
import { useToolsDialog } from "./toolsStore";
import styles from "./Tools.module.css";

const EMPTY_STATS: DecompileStats = { classes: 0, success: 0, copied: 0, failed: 0, skipped: 0 };

interface ProgressState {
  done: number;
  total: number;
  active: number;
  activeTasks: { desc: string; elapsedSecs: number }[];
  stats: DecompileStats;
}

function formatSeconds(seconds: number): string {
  if (seconds < 60) return `${seconds.toFixed(1)}s`;
  const total = Math.round(seconds);
  return `${Math.floor(total / 60)}m${String(total % 60).padStart(2, "0")}s`;
}

function statsSummary(summary: NccSummary): string {
  return [
    formatMessage(tx("Modules: {modules}"), { modules: summary.modules }),
    formatMessage(tx("Tasks: {tasks}"), { tasks: summary.tasks }),
    formatMessage(tx("Classes: {classes}"), { classes: summary.stats.classes }),
    formatMessage(tx("Success: {count}"), { count: summary.stats.success }),
    formatMessage(tx("Copied: {count}"), { count: summary.stats.copied }),
    formatMessage(tx("Failed: {count}"), { count: summary.stats.failed }),
    formatMessage(tx("Skipped: {n}"), { n: summary.stats.skipped }),
  ].join(" ");
}

export function NccDecompilerDialog() {
  const close = useToolsDialog((s) => s.close);
  const [settings] = useState(loadSettings);
  const [home, setHome] = useState(settings.nccHome);
  const [outputDir, setOutputDir] = useState(settings.nccOutputDir);
  const [info, setInfo] = useState<NccInfo | null>(null);
  const [checked, setChecked] = useState<ReadonlySet<string>>(new Set());
  const [webapp, setWebapp] = useState<"fbip" | "nccloud">("fbip");
  const [hotwebsClasses, setHotwebsClasses] = useState(false);
  const [hotwebsLib, setHotwebsLib] = useState(false);
  const [external, setExternal] = useState(false);
  const [overwrite, setOverwrite] = useState(false);
  const [cpuPercent, setCpuPercent] = useState(60);
  const [running, setRunning] = useState(false);
  const [log, setLog] = useState<string[]>([]);
  const [progress, setProgress] = useState<ProgressState>({
    done: 0,
    total: 0,
    active: 0,
    activeTasks: [],
    stats: EMPTY_STATS,
  });
  const [status, setStatus] = useState<"ready" | "running" | "stopped" | "done" | "error">("ready");
  const [error, setError] = useState<string | null>(null);
  const requestRef = useRef<number | null>(null);
  const lastLoadedHome = useRef("");

  const cores = typeof navigator !== "undefined" && navigator.hardwareConcurrency ? navigator.hardwareConcurrency : 4;
  const threads = Math.max(1, Math.round((cores * cpuPercent) / 100));

  async function loadModules(rawHome: string): Promise<NccInfo | null> {
    const trimmed = rawHome.trim();
    lastLoadedHome.current = trimmed;
    if (!trimmed) {
      setInfo(null);
      setChecked(new Set());
      return null;
    }
    try {
      const next = await call(commands.patchNccInfo(trimmed));
      setInfo(next);
      setChecked(new Set(next.modules));
      setWebapp(next.hasNccloud && !next.hasFbip ? "nccloud" : "fbip");
      return next;
    } catch {
      setInfo(null);
      setChecked(new Set());
      return null;
    }
  }

  useEffect(() => {
    const initial = settings.nccHome.trim();
    if (initial) void loadModules(initial);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- initial load only
  }, []);

  async function browse(target: "home" | "output") {
    const current = target === "home" ? home : outputDir;
    const picked = await openFileDialog({ directory: true, defaultPath: current || undefined });
    if (typeof picked !== "string") return;
    const path = ipcPath(picked);
    if (target === "home") {
      setHome(path);
      void loadModules(path);
    } else {
      setOutputDir(path);
    }
  }

  function toggleModule(name: string, on: boolean) {
    setChecked((current) => {
      const next = new Set(current);
      if (on) next.add(name);
      else next.delete(name);
      return next;
    });
  }

  function setAllModules(on: boolean) {
    setChecked(on ? new Set(info?.modules ?? []) : new Set());
  }

  function appendLogs(lines: string[]) {
    if (!lines.length) return;
    setLog((prev) => {
      const next = [...prev, ...lines];
      return next.length > 500 ? next.slice(next.length - 500) : next;
    });
  }

  async function start() {
    if (running) return;
    setError(null);
    const trimmedHome = home.trim();
    const trimmedOut = outputDir.trim();
    if (!trimmedHome || !trimmedOut) {
      setError(tx("Fill in both paths"));
      return;
    }
    const kind = await call(commands.fsEntryKind(ipcPath(trimmedHome))).catch(() => null);
    if (kind !== "dir") {
      setError(tx("The NCC directory does not exist"));
      return;
    }
    let modules = [...checked];
    if (trimmedHome !== lastLoadedHome.current) {
      const fresh = await loadModules(trimmedHome);
      modules = fresh ? fresh.modules : [];
    }
    if (modules.length === 0 && !hotwebsClasses && !hotwebsLib && !external) {
      setError(tx("Select at least one module or hotwebs option"));
      return;
    }
    updateSettings({ nccHome: trimmedHome, nccOutputDir: trimmedOut });
    setRunning(true);
    setStatus("running");
    setLog([]);
    setProgress({ done: 0, total: 0, active: 0, activeTasks: [], stats: EMPTY_STATS });
    const requestId = nextRequestId();
    requestRef.current = requestId;
    const channel = new Channel<NccEvent>();
    channel.onmessage = (event) => {
      if (event.type === "log") {
        setLog((prev) => {
          const next = [...prev, event.message];
          return next.length > 500 ? next.slice(next.length - 500) : next;
        });
      } else {
        setProgress({
          done: event.done,
          total: event.total,
          active: event.active,
          activeTasks: event.active_tasks.map((task) => ({ desc: task.desc, elapsedSecs: task.elapsedSecs ?? 0 })),
          stats: event.stats,
        });
      }
    };
    try {
      const summary = await call(
        commands.patchNccDecompile(
          requestId,
          {
            home: trimmedHome,
            outputDir: trimmedOut,
            modules,
            hotwebsClasses,
            hotwebsLib,
            external,
            webapp,
            overwrite,
            threads,
          },
          channel,
        ),
      );
      setRunning(false);
      requestRef.current = null;
      const tail = `${summary.stopped ? tx("=== Stopped ===") : tx("=== Completed ===")}\n${statsSummary(summary)}`;
      appendLogs([tail]);
      if (summary.stopped) {
        setStatus("stopped");
      } else {
        setStatus("done");
        await showInfo(tx("Decompilation Complete"), `${tx("Decompilation complete!")}\n\n${statsSummary(summary)}`);
      }
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      setRunning(false);
      requestRef.current = null;
      setStatus("error");
      setError(message);
      appendLogs([`${tx("Error")}: ${message}`]);
    }
  }

  function stop() {
    if (!running || requestRef.current == null) return;
    appendLogs([`[${tx("Stop")}] ${tx("Saving index…")}`]);
    void commands.cancelRequest(requestRef.current);
  }

  function handleClose() {
    if (requestRef.current != null) void commands.cancelRequest(requestRef.current);
    close();
  }

  const percent = progress.total > 0 ? Math.floor((progress.done * 100) / progress.total) : 0;
  const statsLine = formatMessage(
    tx(
      "Tasks: {done}/{total} | Threads: {active} | Classes: {classes} (success: {success} copied: {copied} failed: {failed} skipped: {skipped})",
    ),
    {
      done: progress.done,
      total: progress.total,
      active: progress.active,
      classes: progress.stats.classes,
      success: progress.stats.success,
      copied: progress.stats.copied,
      failed: progress.stats.failed,
      skipped: progress.stats.skipped,
    },
  );
  const activeLine =
    progress.activeTasks.length > 0
      ? `${tx("Running")}: ${progress.activeTasks
          .map(
            (task) =>
              `${task.desc} (${formatMessage(tx("{seconds} elapsed"), { seconds: formatSeconds(task.elapsedSecs) })})`,
          )
          .join("; ")}`
      : "";
  const statusLabel =
    status === "running"
      ? tx("Running...")
      : status === "stopped"
        ? tx("Stopped")
        : status === "done"
          ? tx("Completed")
          : status === "error"
            ? tx("Failed")
            : tx("Ready");

  return (
    <Dialog
      open
      modeless
      title={tx("NCC Decompiler")}
      onClose={handleClose}
      width={1000}
      maxHeight={820}
      buttons={[{ label: tx("Close"), role: "cancel", onClick: handleClose }]}
    >
      <div className={styles.body}>
        <div className={styles.section}>
          <div className={styles.sectionTitle}>
            <T>Configuration</T>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>NCC Home</T>
            </span>
            <div className={styles.grow2}>
              <Input
                value={home}
                mono
                onChange={(e) => setHome(e.target.value)}
                onBlur={() => {
                  const trimmed = home.trim();
                  if (trimmed && trimmed !== lastLoadedHome.current) void loadModules(trimmed);
                }}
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
              <T>NCC version</T>
            </span>
            <div className={styles.radioGroup}>
              <label className={styles.radio}>
                <input
                  type="radio"
                  name="ncc-webapp"
                  checked={webapp === "nccloud"}
                  onChange={() => setWebapp("nccloud")}
                />
                8.0 (nccloud)
              </label>
              <label className={styles.radio}>
                <input type="radio" name="ncc-webapp" checked={webapp === "fbip"} onChange={() => setWebapp("fbip")} />
                8.1 (fbip)
              </label>
            </div>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Hotwebs</T>
            </span>
            <div className={styles.radioGroup}>
              <span className={styles.checkWrap} title="hotwebs/{app}/WEB-INF/classes">
                <Checkbox checked={hotwebsClasses} onChange={setHotwebsClasses} label={tx("Decompile classes")} />
              </span>
              <span className={styles.checkWrap} title="jars under hotwebs/*/WEB-INF/lib">
                <Checkbox checked={hotwebsLib} onChange={setHotwebsLib} label={tx("Decompile lib jars")} />
              </span>
              <span className={styles.checkWrap} title="External directory beside modules (lib and classes)">
                <Checkbox checked={external} onChange={setExternal} label={tx("Decompile external directory")} />
              </span>
            </div>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Output mode</T>
            </span>
            <div className={styles.radioGroup}>
              <label className={styles.radio}>
                <input type="radio" name="ncc-mode" checked={!overwrite} onChange={() => setOverwrite(false)} />
                <T>Append</T>
              </label>
              <span title={tx("Clears the module output folders first; class_index.txt is regenerated")}>
                <label className={styles.radio}>
                  <input type="radio" name="ncc-mode" checked={overwrite} onChange={() => setOverwrite(true)} />
                  <T>Overwrite</T>
                </label>
              </span>
            </div>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Decompiler</T>
            </span>
            <span className={`${styles.status} ${styles.ok}`}>CFR 0.152 (Java bytecode decompiler)</span>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>CPU (%)</span>
            <Input
              type="number"
              min={10}
              max={100}
              step={5}
              value={cpuPercent}
              className={styles.side}
              onChange={(e) => {
                const next = Number(e.target.value);
                if (Number.isFinite(next)) setCpuPercent(Math.min(100, Math.max(10, Math.round(next / 5) * 5)));
              }}
              aria-label="CPU (%)"
            />
            <span className={styles.hint}>({formatMessage(tx("cores: {count}"), { count: cores })})</span>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Threads</T>
            </span>
            <span className={`${styles.status} ${styles.ok}`}>
              {formatMessage(tx("{count} threads"), { count: threads })}
            </span>
          </div>
        </div>

        <div className={styles.split}>
          <div className={styles.side}>
            <div className={styles.sectionTitle}>
              <T>Module selection</T>
            </div>
            <div className={styles.row}>
              <Button variant="secondary" size="small" onClick={() => setAllModules(true)}>
                <T>Select All</T>
              </Button>
              <Button variant="secondary" size="small" onClick={() => setAllModules(false)}>
                <T>Deselect All</T>
              </Button>
            </div>
            <div className={styles.moduleList}>
              {info && info.modules.length > 0 ? (
                info.modules.map((name) => (
                  <Checkbox
                    key={name}
                    checked={checked.has(name)}
                    onChange={(on) => toggleModule(name, on)}
                    label={name}
                  />
                ))
              ) : (
                <span className={styles.hint}>
                  {lastLoadedHome.current ? tx("(no modules found)") : tx("Select a Home to load modules")}
                </span>
              )}
            </div>
            <span className={styles.status}>
              {lastLoadedHome.current && info
                ? formatMessage(tx("{count} modules"), { count: info.modules.length })
                : ""}
            </span>
          </div>
          <div className={styles.main}>
            <div className={styles.sectionTitle}>
              <T>Progress</T>
            </div>
            <div className={styles.progressOuter}>
              <div className={styles.progressBar} style={{ width: `${percent}%` }} />
              <span className={styles.progressText}>{percent}%</span>
            </div>
            <span className={styles.status}>{statsLine}</span>
            <textarea
              className={`${styles.log} ${styles.logTall}`}
              readOnly
              value={log.join("\n")}
              aria-label={tx("Log")}
            />
            <span className={styles.status}>
              {statusLabel}
              {activeLine ? ` | ${activeLine}` : ""}
            </span>
          </div>
        </div>

        {error && (
          <div className={styles.errorBox} role="alert">
            {error}
          </div>
        )}
        <div className={styles.buttonRow}>
          <Button variant="primary" disabled={running} onClick={() => void start()}>
            <T>Start Decompiling</T>
          </Button>
          <Button variant="secondary" disabled={!running} onClick={stop}>
            <T>Stop</T>
          </Button>
          <Button variant="secondary" disabled={running} onClick={() => setLog([])}>
            <T>Clear Log</T>
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
