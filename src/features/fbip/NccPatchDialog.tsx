/**
 * The NCC patch export dialog (the plugin's `ExportNCCPatchConfigForm`): three tabs
 * (basic info, extended info, defects & install notes), the selected-file table with
 * its editable module column, and the export through `fbip_patch_export`.
 */
import { useEffect, useRef, useState } from "react";
import { formatMessage, tx } from "@/platform/i18n";
import { call, commands, type NccPatchRequest, type PatchPlanRow } from "@/platform/ipc";
import { open as openFileDialog } from "@/platform/dialog";
import { openDirectory } from "@/platform/fileManager";
import { ipcPath } from "@/platform/paths";
import { showError } from "@/workbench/messages";
import { Button, Checkbox, Dialog, Input, Select, T, type SelectOption } from "@/ui";
import { loadSettings, saveSettings } from "./model";
import { useFbipDialog } from "./store";
import styles from "./Fbip.module.css";

/** Stable empty selection: the plan effect must not re-run when the store is closed. */
const NO_PATHS: string[] = [];

/** The folder the export writes beside the zip (`<name>.zip` and `<name>/` share it). */
function patchFolderOf(zipPath: string): string {
  return zipPath.replace(/\.zip$/i, "");
}

/** The directory a path is in (both separators, as the dialogs' paths use). */
function directoryOf(path: string): string {
  const index = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return index > 0 ? path.slice(0, index) : path;
}

/** A defect row with a stable identity for the table key. */
interface BugRow {
  id: number;
  bugNum: string;
  bugDesc: string;
}

/** The plugin's combo values; they are written into `packmetadata.xml` as data. */
const PATCH_TYPES = ["BUG修复补丁", "新增功能补丁", "适应性补丁", "多语言补丁", "升级补丁", "文档补丁", "诊断补丁"];
const PRIORITIES = ["高危补丁", "安全漏洞补丁"];

const VERSIONS = ["1811", "1903", "2005", "2105", "2111"];
const OSES = ["Linux", "Windows", "AIX", "Solaris"];
const MIDDLEWARES = ["Weblogic", "Websphere 7.0", "Yonyou Middleware V5", "Yonyou Middleware V6"];
const DATABASES = ["DB2 V9.7", "SQL Server 2008 R2", "Oracle 10", "Oracle 11"];

/** `ExportNCCPatchConfigForm.PATCH_NAME_PATTERN` plus the forbidden-path characters. */
const PATCH_NAME_RE = /^[一-龥A-Za-z0-9._-]+$/;
const PATCH_NAME_BAD = /[\\/:*?"<>|]/;

function defaultPatchName(provider: string): string {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, "0");
  const stamp = `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}_${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}`;
  return `patch_补丁_V1_${provider}_${stamp}`;
}

type TabId = "basic" | "extra" | "bugs";

function CheckGroup({
  label,
  values,
  selected,
  onChange,
}: {
  label: string;
  values: string[];
  selected: string[];
  onChange: (next: string[]) => void;
}) {
  return (
    <div className={styles.section}>
      <div className={styles.sectionTitle}>{label}</div>
      <div className={styles.checks}>
        {values.map((v) => (
          <Checkbox
            key={v}
            checked={selected.includes(v)}
            label={<span>{v}</span>}
            onChange={(on) => onChange(on ? [...selected, v] : selected.filter((x) => x !== v))}
          />
        ))}
      </div>
    </div>
  );
}

interface Status {
  text: string;
  kind: "ok" | "warn" | "error";
}

export function NccPatchDialog() {
  const current = useFbipDialog((s) => s.current);
  const close = useFbipDialog((s) => s.close);
  const paths = current?.kind === "patch" ? current.paths : NO_PATHS;
  const [settings] = useState(loadSettings);
  const [tab, setTab] = useState<TabId>("basic");

  const [provider, setProvider] = useState(settings.provider || "yonyou");
  const [patchId] = useState(() => crypto.randomUUID());
  const [patchName, setPatchName] = useState(() => defaultPatchName(settings.provider || "yonyou"));
  /** What this patch changes; composed onto the export name. */
  const [content, setContent] = useState("");
  const [patchType, setPatchType] = useState(PATCH_TYPES[0]!);
  const [priority, setPriority] = useState(PRIORITIES[0]!);
  const [includeSrc, setIncludeSrc] = useState(true);
  const [exportPath, setExportPath] = useState(settings.exportPath);
  const [department, setDepartment] = useState(settings.department || "1");
  const [rows, setRows] = useState<PatchPlanRow[]>([]);

  const [needDeploy, setNeedDeploy] = useState(false);
  const [rebuildAppletJar, setRebuildAppletJar] = useState(false);
  const [referPatch, setReferPatch] = useState("");
  const [editModule, setEditModule] = useState("");
  const [relyPatch, setRelyPatch] = useState("");
  const [keyword, setKeyword] = useState("");
  const [patchDesc, setPatchDesc] = useState("");
  const [versions, setVersions] = useState<string[]>([...VERSIONS]);
  const [oss, setOss] = useState<string[]>([...OSES]);
  const [middlewares, setMiddlewares] = useState<string[]>([...MIDDLEWARES]);
  const [databases, setDatabases] = useState<string[]>([...DATABASES]);

  const [bugs, setBugs] = useState<BugRow[]>([]);
  const bugIdRef = useRef(0);
  const [bugIndex, setBugIndex] = useState(0);
  const [preWork, setPreWork] = useState("");
  const [patchInstall, setPatchInstall] = useState("");
  const [lastWork, setLastWork] = useState("");
  const [verifyWork, setVerifyWork] = useState("");
  const [otherWork, setOtherWork] = useState("");

  const [status, setStatus] = useState<Status | null>(null);
  /** The zip the last successful export wrote, for the open buttons. */
  const [exported, setExported] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (paths.length === 0) return;
    let alive = true;
    void call(commands.fbipPatchPlan(paths.map(ipcPath)))
      .then((plan) => {
        if (alive) setRows(plan);
      })
      .catch((e: unknown) => {
        if (alive) setStatus({ text: e instanceof Error ? e.message : String(e), kind: "error" });
      });
    return () => {
      alive = false;
    };
  }, [paths]);

  async function chooseExportPath() {
    const picked = await openFileDialog({ directory: true, defaultPath: exportPath || undefined });
    if (typeof picked === "string") setExportPath(ipcPath(picked));
  }

  /** `补丁内容` rides the name after a separator, e.g. `patch_补丁_V1_yonyou_…_修复收款单`. */
  const exportName = content.trim() ? `${patchName.trim()}_${content.trim()}` : patchName.trim();

  async function exportPatch() {
    if (busy) return;
    const name = exportName;
    if (!name) {
      await showError(tx("Export patch"), tx("Enter the patch name."));
      return;
    }
    if (name.includes("..") || PATCH_NAME_BAD.test(name) || !PATCH_NAME_RE.test(name)) {
      await showError(
        tx("Export patch"),
        tx(
          'The patch name contains invalid characters (no .. / \\ : * ? " < > |); only Chinese, letters, digits, dot, underscore and dash are allowed.',
        ),
      );
      return;
    }
    const path = exportPath.trim();
    if (!path) {
      await showError(tx("Export patch"), tx("Choose the export directory."));
      return;
    }
    if (!provider.trim()) {
      await showError(tx("Export patch"), tx("Fill in the provider on the Extended info tab."));
      return;
    }
    if (!department.trim()) {
      await showError(tx("Export patch"), tx("Fill in the provider department on the Extended info tab."));
      return;
    }
    const home = settings.homePath.trim();
    if (!home) {
      await showError(tx("Export patch"), tx("Configure the FBIP Home first (Tools › FBIP Home Configuration)."));
      return;
    }
    const request: NccPatchRequest = {
      patchId,
      patchName: exportName,
      includeSrc,
      patchType,
      priority,
      referPatch: referPatch.trim(),
      editModule: editModule.trim(),
      relyPatch: relyPatch.trim(),
      keyword: keyword.trim(),
      patchDesc: patchDesc.trim(),
      exportPath: path,
      needDeploy,
      rebuildAppletJar,
      provider: provider.trim(),
      department: department.trim(),
      applyVersion: versions.join(","),
      canAppliedOs: oss.join(","),
      canAppliedMiddleware: middlewares.join(","),
      canAppliedDb: databases.join(","),
      bugs: bugs.map((b) => ({ bugNum: b.bugNum, bugDesc: b.bugDesc })),
      preWork,
      patchInstall,
      lastWork,
      verifyWork,
      otherWork,
      files: rows.map((r) => ({ path: r.path, module: r.module.trim() || r.module })),
      autoClient: true,
    };
    setBusy(true);
    setExported(null);
    setStatus({ text: tx("Exporting…"), kind: "ok" });
    try {
      const result = await call(commands.fbipPatchExport(home, request));
      saveSettings({ exportPath: path, provider: provider.trim(), department: department.trim() });
      setExported(result.zipPath);
      setStatus({
        text: formatMessage(tx("Exported {count} files to {path}"), {
          count: result.fileCount,
          path: result.zipPath,
        }),
        kind: "ok",
      });
    } catch (e) {
      setStatus({ text: e instanceof Error ? e.message : String(e), kind: "error" });
    } finally {
      setBusy(false);
    }
  }

  const typeOptions: SelectOption[] = PATCH_TYPES.map((v) => ({ value: v, label: v, verbatim: true }));
  const priorityOptions: SelectOption[] = PRIORITIES.map((v) => ({ value: v, label: v, verbatim: true }));

  const tabs: { id: TabId; label: string }[] = [
    { id: "basic", label: tx("Basic info") },
    { id: "extra", label: tx("Extended info") },
    { id: "bugs", label: tx("Defects and install notes") },
  ];

  return (
    <Dialog
      open
      modeless
      title={tx("Export patch")}
      onClose={close}
      width={920}
      maxHeight={780}
      buttons={[
        { label: tx("Export"), role: "default", onClick: () => void exportPatch() },
        { label: tx("Cancel"), role: "cancel", onClick: close },
      ]}
    >
      <div className={styles.body}>
        <div className={styles.tabs} role="tablist">
          {tabs.map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={tab === t.id}
              className={`${styles.tab} ${tab === t.id ? styles.tabActive : ""}`}
              onClick={() => setTab(t.id)}
            >
              {t.label}
            </button>
          ))}
        </div>

        {tab === "basic" ? (
          <div className={styles.tabPanel} role="tabpanel">
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Patch ID</T>
              </span>
              <div className={styles.grow2}>
                <Input value={patchId} mono readOnly aria-label={tx("Patch ID")} />
              </div>
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Patch name</T>
              </span>
              <div className={styles.grow2}>
                <Input
                  value={patchName}
                  mono
                  onChange={(e) => setPatchName(e.target.value)}
                  aria-label={tx("Patch name")}
                />
              </div>
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Patch content</T>
              </span>
              <div className={styles.grow2}>
                <Input value={content} onChange={(e) => setContent(e.target.value)} aria-label={tx("Patch content")} />
              </div>
            </div>
            {content.trim() ? (
              <div className={styles.preview}>
                <T>Export name</T>: <code>{exportName}</code>
              </div>
            ) : null}
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Patch type</T>
              </span>
              <div className={styles.grow}>
                <Select value={patchType} options={typeOptions} onChange={setPatchType} aria-label={tx("Patch type")} />
              </div>
              <span className={styles.labelSmall}>
                <T>Priority</T>
              </span>
              <div className={styles.grow}>
                <Select value={priority} options={priorityOptions} onChange={setPriority} aria-label={tx("Priority")} />
              </div>
              <Checkbox checked={includeSrc} label={<T>Include source</T>} onChange={setIncludeSrc} />
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Export path</T>
              </span>
              <div className={styles.grow2}>
                <Input value={exportPath} mono readOnly aria-label={tx("Export path")} />
              </div>
              <Button variant="secondary" onClick={() => void chooseExportPath()}>
                <T>Choose directory…</T>
              </Button>
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Provider</T>
              </span>
              <div className={styles.grow}>
                <Input value={provider} onChange={(e) => setProvider(e.target.value)} aria-label={tx("Provider")} />
              </div>
              <span className={styles.labelSmall}>
                <T>Provider department</T>
              </span>
              <div className={styles.grow}>
                <Input
                  value={department}
                  onChange={(e) => setDepartment(e.target.value)}
                  aria-label={tx("Provider department")}
                />
              </div>
            </div>
            <div className={styles.section}>
              <div className={styles.sectionTitle}>
                <T>Selected files</T>
              </div>
              <div className={styles.tableWrap}>
                <table className={styles.table}>
                  <thead>
                    <tr>
                      <th>
                        <T>Module after export (double-click to edit)</T>
                      </th>
                      <th>
                        <T>Selected file directory</T>
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {rows.map((row, i) => (
                      <tr key={row.path}>
                        <td>
                          <Input
                            value={row.module}
                            mono
                            aria-label={tx("Module after export (double-click to edit)")}
                            onChange={(e) =>
                              setRows((prev) => prev.map((r, j) => (j === i ? { ...r, module: e.target.value } : r)))
                            }
                          />
                        </td>
                        <td className={`${styles.cell} ${styles.mono}`} title={row.displayPath}>
                          {row.displayPath}
                        </td>
                      </tr>
                    ))}
                    {rows.length === 0 ? (
                      <tr>
                        <td colSpan={2} className={styles.muted}>
                          <T>No files selected</T>
                        </td>
                      </tr>
                    ) : null}
                  </tbody>
                </table>
              </div>
            </div>
          </div>
        ) : null}

        {tab === "extra" ? (
          <div className={styles.tabPanel} role="tabpanel">
            <div className={styles.checks}>
              <Checkbox checked={needDeploy} label={<T>Deploy after install</T>} onChange={setNeedDeploy} />
              <Checkbox
                checked={rebuildAppletJar}
                label={<T>Rebuild the client Applet jar</T>}
                onChange={setRebuildAppletJar}
              />
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Referenced patch</T>
              </span>
              <div className={styles.grow}>
                <Input
                  value={referPatch}
                  onChange={(e) => setReferPatch(e.target.value)}
                  aria-label={tx("Referenced patch")}
                />
              </div>
              <span className={styles.labelSmall}>
                <T>Edited module</T>
              </span>
              <div className={styles.grow}>
                <Input
                  value={editModule}
                  onChange={(e) => setEditModule(e.target.value)}
                  aria-label={tx("Edited module")}
                />
              </div>
            </div>
            <div className={styles.row}>
              <span className={styles.label}>
                <T>Patch dependency</T>
              </span>
              <div className={styles.grow}>
                <Input
                  value={relyPatch}
                  onChange={(e) => setRelyPatch(e.target.value)}
                  aria-label={tx("Patch dependency")}
                />
              </div>
              <span className={styles.labelSmall}>
                <T>Search keywords</T>
              </span>
              <div className={styles.grow}>
                <Input
                  value={keyword}
                  onChange={(e) => setKeyword(e.target.value)}
                  aria-label={tx("Search keywords")}
                />
              </div>
            </div>
            <div className={styles.field}>
              <span className={styles.label}>
                <T>Patch description</T>
              </span>
              <div className={styles.control}>
                <Input
                  value={patchDesc}
                  onChange={(e) => setPatchDesc(e.target.value)}
                  aria-label={tx("Patch description")}
                />
              </div>
            </div>
            <CheckGroup label={tx("Product versions")} values={VERSIONS} selected={versions} onChange={setVersions} />
            <CheckGroup label={tx("Applicable operating systems")} values={OSES} selected={oss} onChange={setOss} />
            <CheckGroup
              label={tx("Applicable middleware")}
              values={MIDDLEWARES}
              selected={middlewares}
              onChange={setMiddlewares}
            />
            <CheckGroup
              label={tx("Applicable databases")}
              values={DATABASES}
              selected={databases}
              onChange={setDatabases}
            />
          </div>
        ) : null}

        {tab === "bugs" ? (
          <div className={styles.tabPanel} role="tabpanel">
            <div className={styles.section}>
              <div className={styles.row}>
                <div className={styles.sectionTitle}>
                  <T>Defects</T>
                </div>
                <Button
                  variant="secondary"
                  onClick={() => {
                    const id = ++bugIdRef.current;
                    setBugs((prev) => [...prev, { id, bugNum: "", bugDesc: "" }]);
                    setBugIndex(bugs.length);
                  }}
                >
                  <T>Add</T>
                </Button>
                <Button
                  variant="secondary"
                  disabled={bugs.length === 0}
                  onClick={() => {
                    setBugs((prev) => prev.filter((_, i) => i !== bugIndex));
                    setBugIndex(0);
                  }}
                >
                  <T>Delete</T>
                </Button>
              </div>
              <div className={styles.tableWrap}>
                <table className={styles.table}>
                  <thead>
                    <tr>
                      <th>
                        <T>Row</T>
                      </th>
                      <th>
                        <T>Bug number</T>
                      </th>
                      <th>
                        <T>Bug description</T>
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {bugs.map((bug, i) => (
                      <tr
                        key={bug.id}
                        className={i === bugIndex ? styles.selected : undefined}
                        onClick={() => setBugIndex(i)}
                      >
                        <td className={styles.muted}>{i + 1}</td>
                        <td>
                          <Input
                            value={bug.bugNum}
                            mono
                            aria-label={tx("Bug number")}
                            onChange={(e) =>
                              setBugs((prev) => prev.map((b, j) => (j === i ? { ...b, bugNum: e.target.value } : b)))
                            }
                          />
                        </td>
                        <td>
                          <Input
                            value={bug.bugDesc}
                            aria-label={tx("Bug description")}
                            onChange={(e) =>
                              setBugs((prev) => prev.map((b, j) => (j === i ? { ...b, bugDesc: e.target.value } : b)))
                            }
                          />
                        </td>
                      </tr>
                    ))}
                    {bugs.length === 0 ? (
                      <tr>
                        <td colSpan={3} className={styles.muted}>
                          <T>No defects</T>
                        </td>
                      </tr>
                    ) : null}
                  </tbody>
                </table>
              </div>
            </div>
            <div className={styles.section}>
              <div className={styles.sectionTitle}>
                <T>Install notes</T>
              </div>
              <div className={styles.field}>
                <span className={styles.labelSmall}>
                  <T>Prerequisite work</T>
                </span>
                <textarea
                  className={styles.textarea}
                  value={preWork}
                  aria-label={tx("Prerequisite work")}
                  onChange={(e) => setPreWork(e.target.value)}
                />
              </div>
              <div className={styles.field}>
                <span className={styles.labelSmall}>
                  <T>Patch install</T>
                </span>
                <textarea
                  className={styles.textarea}
                  value={patchInstall}
                  aria-label={tx("Patch install")}
                  onChange={(e) => setPatchInstall(e.target.value)}
                />
              </div>
              <div className={styles.field}>
                <span className={styles.labelSmall}>
                  <T>Follow-up work</T>
                </span>
                <textarea
                  className={styles.textarea}
                  value={lastWork}
                  aria-label={tx("Follow-up work")}
                  onChange={(e) => setLastWork(e.target.value)}
                />
              </div>
              <div className={styles.field}>
                <span className={styles.labelSmall}>
                  <T>Verification work</T>
                </span>
                <textarea
                  className={styles.textarea}
                  value={verifyWork}
                  aria-label={tx("Verification work")}
                  onChange={(e) => setVerifyWork(e.target.value)}
                />
              </div>
              <div className={styles.field}>
                <span className={styles.labelSmall}>
                  <T>Other information</T>
                </span>
                <textarea
                  className={styles.textarea}
                  value={otherWork}
                  aria-label={tx("Other information")}
                  onChange={(e) => setOtherWork(e.target.value)}
                />
              </div>
            </div>
          </div>
        ) : null}

        {status ? (
          <div
            className={`${styles.status} ${status.kind === "ok" ? styles.ok : status.kind === "warn" ? styles.warn : styles.error}`}
          >
            {status.text}
          </div>
        ) : null}
        {exported ? (
          <div className={styles.buttonRow}>
            {/* Navigate into the patch folder (its contents) and into the folder that
                holds the zip — `revealInFileManager` on a directory opens its parent. */}
            <Button
              variant="secondary"
              onClick={() => void openDirectory(patchFolderOf(exported))}
              aria-label={tx("Open Patch")}
            >
              <T>Open Patch</T>
            </Button>
            <Button
              variant="secondary"
              onClick={() => void openDirectory(directoryOf(exported))}
              aria-label={tx("Open Patch Folder")}
            >
              <T>Open Patch Folder</T>
            </Button>
          </div>
        ) : null}
      </div>
    </Dialog>
  );
}
