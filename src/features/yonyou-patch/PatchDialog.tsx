/**
 * Yonyou patch export dialog: the file table the backend mapped, the layout options
 * (war / Spring Boot, sources, lib directories, tool package) and the name fields.
 */
import { useEffect, useState } from "react";
import { useProject } from "@/platform/project";
import { formatMessage, tx } from "@/platform/i18n";
import {
  call,
  commands,
  type PatchExportRequest,
  type PatchKind,
  type PatchPlan,
  type PatchRow,
  type SearchMode,
} from "@/platform/ipc";
import { open as openFileDialog } from "@/platform/dialog";
import { openDirectory, openWithSystemApp } from "@/platform/fileManager";
import { notifications } from "@/workbench/contributions";
import { confirm } from "@/workbench/messages";
import { Button, Checkbox, Dialog, Input, Select, Spinner, T } from "@/ui";
import {
  PATCH_PRIORITIES,
  PATCH_TYPES,
  countRows,
  frontendFolderName,
  loadSettings,
  previewName,
  statusLabel,
  updateSettings,
  type PatchSettings,
} from "./model";
import { clearPatchList, loadPatchList } from "./patchList";
import { usePatchDialog, type PatchDialogRequest } from "./store";
import styles from "./YonyouPatch.module.css";

const TITLES: Record<PatchKind, string> = {
  idoc: "Export iDOC Patch",
  fbip: "Export FBIP 8.2 Patch",
  sources: "Export Project Sources",
};

const IDOC_SERVICES = ["cloudrecord-file", "cloudrecord-imw", "cloudrecord-metadata", "cloudrecord-web"];

function directoryOf(path: string): string {
  const index = Math.max(path.lastIndexOf("/"), path.lastIndexOf("\\"));
  return index > 0 ? path.slice(0, index) : path;
}

export function PatchDialogHost() {
  const request = usePatchDialog((s) => s.request);
  if (!request) return null;
  return <PatchDialog key={request.id} request={request} />;
}

function PatchDialog({ request }: { request: PatchDialogRequest }) {
  const close = usePatchDialog((s) => s.close);
  const projectRoot = useProject((s) => s.project?.root ?? "");
  const [settings] = useState<PatchSettings>(loadSettings);
  const [plan, setPlan] = useState<PatchPlan | null>(null);
  const [checked, setChecked] = useState<ReadonlySet<string>>(new Set());
  const [loadError, setLoadError] = useState<string | null>(null);
  const [exportError, setExportError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [jira, setJira] = useState("");
  const [remark, setRemark] = useState("");
  const [developer, setDeveloper] = useState(settings.developer);
  const [version, setVersion] = useState(settings.version);
  const [exportDir, setExportDir] = useState(settings.exportDir || projectRoot);
  const [format, setFormat] = useState<PatchSettings["format"]>(settings.format);
  const [includeSources, setIncludeSources] = useState(settings.includeSources);
  const [createFrontendFolder, setCreateFrontendFolder] = useState(settings.createFrontendFolder);
  const [toolPackage, setToolPackage] = useState(settings.toolPackage && request.kind === "idoc");
  const [provider, setProvider] = useState(settings.provider);
  const [department, setDepartment] = useState(settings.department);
  const [patchType, setPatchType] = useState(settings.patchType);
  const [priority, setPriority] = useState(settings.priority);
  const [upgradeJar, setUpgradeJar] = useState(false);
  const [libServices, setLibServices] = useState<ReadonlySet<string>>(new Set());
  const [zipName, setZipName] = useState("");
  const [searchKeyword, setSearchKeyword] = useState("");
  const [searchScope, setSearchScope] = useState<"project" | "dir">("project");
  const [searchDir, setSearchDir] = useState("");
  const [searchMode, setSearchMode] = useState<SearchMode>("name");
  const [searchHits, setSearchHits] = useState<PatchRow[] | null>(null);
  const [searchChecked, setSearchChecked] = useState<ReadonlySet<string>>(new Set());
  const [searching, setSearching] = useState(false);
  const [searchStatus, setSearchStatus] = useState<string | null>(null);
  const [stamp] = useState(() => new Date());

  useEffect(() => {
    let live = true;
    void call(commands.patchPlan(request.kind, request.paths))
      .then(async (next) => {
        if (!live) return;
        if (next.rows.length > 150) {
          const proceed = await confirm({
            title: tx("File Count Notice"),
            message: formatMessage(
              tx("You selected {count} files (more than {limit}). Processing many files may be slow. Continue?"),
              { count: next.rows.length, limit: 150 },
            ),
            ok: tx("Continue"),
          });
          if (!proceed) {
            close();
            return;
          }
        }
        if (!live) return;
        setPlan(next);
        setChecked(new Set(next.rows.filter((row) => row.applicable).map((row) => row.path)));
      })
      .catch((e: unknown) => live && setLoadError(e instanceof Error ? e.message : String(e)));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `close` is stable
  }, [request]);

  const rows = plan?.rows ?? [];
  const counts = countRows(rows);
  const nameInput = { version, jira, remark, developer };
  const namePreview =
    request.kind === "sources"
      ? zipName || previewName("sources", nameInput, stamp)
      : previewName(request.kind, nameInput, stamp);
  const selected = rows.filter((row) => checked.has(row.path));
  const loading = plan === null && loadError === null;
  const canExport = !busy && !loading && selected.length > 0;

  function toggle(path: string, on: boolean) {
    setChecked((current) => {
      const next = new Set(current);
      if (on) next.add(path);
      else next.delete(path);
      return next;
    });
  }

  function selectAll(on: boolean) {
    setChecked(on ? new Set(rows.filter((row) => row.applicable).map((row) => row.path)) : new Set());
  }

  function toggleLibService(service: string, on: boolean) {
    setLibServices((current) => {
      const next = new Set(current);
      if (on) next.add(service);
      else next.delete(service);
      return next;
    });
  }

  async function browse() {
    const picked = await openFileDialog({ directory: true, defaultPath: exportDir || projectRoot });
    if (typeof picked === "string") setExportDir(picked);
  }

  async function browseSearchDir() {
    const picked = await openFileDialog({ directory: true, defaultPath: searchDir || projectRoot });
    if (typeof picked === "string") setSearchDir(picked);
  }

  /** Adds rows the export table does not have yet, checked; returns how many were added. */
  function mergePlan(nextRows: PatchRow[]): number {
    if (!plan) return 0;
    const existing = new Set(plan.rows.map((row) => row.path));
    const added: PatchRow[] = [];
    for (const row of nextRows) {
      if (row.applicable && !existing.has(row.path)) {
        existing.add(row.path);
        added.push(row);
      }
    }
    if (added.length > 0) {
      setPlan({ ...plan, rows: [...plan.rows, ...added] });
      setChecked((current) => new Set([...current, ...added.map((row) => row.path)]));
    }
    return added.length;
  }

  function toggleSearch(path: string, on: boolean) {
    setSearchChecked((current) => {
      const next = new Set(current);
      if (on) next.add(path);
      else next.delete(path);
      return next;
    });
  }

  function setAllSearch(on: boolean) {
    setSearchChecked(
      on ? new Set((searchHits ?? []).filter((hit) => hit.applicable).map((hit) => hit.path)) : new Set(),
    );
  }

  async function doSearch() {
    const keyword = searchKeyword.trim();
    if (!keyword) {
      setSearchStatus(tx("Enter a keyword"));
      return;
    }
    const root = searchScope === "project" ? projectRoot : searchDir.trim();
    if (!root) {
      setSearchStatus(tx("Choose a search directory"));
      return;
    }
    setSearching(true);
    setSearchStatus(tx("Searching…"));
    try {
      const hits = await call(commands.patchSearch(request.kind, root, keyword, searchMode));
      setSearchHits(hits);
      setSearchChecked(new Set(hits.filter((hit) => hit.applicable).map((hit) => hit.path)));
      setSearchStatus(
        hits.length > 0 ? formatMessage(tx("Found {count} files"), { count: hits.length }) : tx("No matching files"),
      );
    } catch (e) {
      setSearchHits([]);
      setSearchStatus(e instanceof Error ? e.message : String(e));
    } finally {
      setSearching(false);
    }
  }

  async function addSearchHits() {
    const paths = (searchHits ?? [])
      .filter((hit) => hit.applicable && searchChecked.has(hit.path))
      .map((hit) => hit.path);
    if (!paths.length) {
      setSearchStatus(tx("Select files to add"));
      return;
    }
    try {
      const fresh = await call(commands.patchPlan(request.kind, paths));
      const added = mergePlan(fresh.rows);
      setSearchStatus(formatMessage(tx("Added {count} files to the export list"), { count: added }));
    } catch (e) {
      setSearchStatus(e instanceof Error ? e.message : String(e));
    }
  }

  async function importPatchList() {
    let paths: string[];
    try {
      paths = await loadPatchList();
    } catch (e) {
      setSearchStatus(e instanceof Error ? e.message : String(e));
      return;
    }
    if (!paths.length) {
      setSearchStatus(tx("The patch list is empty"));
      return;
    }
    try {
      const fresh = await call(commands.patchPlan(request.kind, paths));
      const added = mergePlan(fresh.rows);
      setSearchStatus(formatMessage(tx("Imported {count} files from the patch list"), { count: added }));
    } catch (e) {
      setSearchStatus(e instanceof Error ? e.message : String(e));
    }
  }

  async function clearList() {
    try {
      await clearPatchList();
    } catch (e) {
      setSearchStatus(e instanceof Error ? e.message : String(e));
      return;
    }
    setSearchStatus(tx("Patch list cleared"));
  }

  async function submit() {
    if (!canExport) return;
    const unresolved = selected.filter((row) => row.status === "missing" || row.status === "unmapped");
    if (unresolved.length > 0 && request.kind !== "sources") {
      const names = unresolved.slice(0, 10).map((row) => `• ${row.fileName}`);
      if (unresolved.length > 10) {
        names.push(formatMessage(tx("… and {count} more files"), { count: unresolved.length }));
      }
      const proceed = await confirm({
        title: tx("Notice"),
        message: formatMessage(
          tx(
            "The following {count} checked files have no matching class file:\n\n{files}\n\nThese files will be skipped. Continue exporting?",
          ),
          { count: unresolved.length, files: names.join("\n") },
        ),
        ok: tx("Continue Export"),
      });
      if (!proceed) return;
    }
    setBusy(true);
    setExportError(null);
    const exportRequest: PatchExportRequest = {
      kind: request.kind,
      paths: selected.map((row) => row.path),
      exportDir,
      name: nameInput,
      format,
      includeSources,
      zipName,
      libServices: upgradeJar ? [...libServices] : [],
      createFrontendFolder,
      toolPackage: toolPackage ? { patchType, priority, provider, department } : null,
    };
    try {
      const result = await call(commands.patchExport(exportRequest));
      updateSettings({
        exportDir,
        developer,
        version,
        format,
        includeSources,
        createFrontendFolder,
        toolPackage,
        provider,
        department,
        patchType,
        priority,
      });
      close();
      notifications().notify({
        level: "info",
        title: tx("Patch exported"),
        body: formatMessage(tx("{name}\n{path}\n{count} files"), {
          name: result.patchName,
          path: result.zipPath,
          count: result.fileCount,
        }),
        group: "tools",
        key: "yonyouPatch.exported",
        userInitiated: true,
        actions: [
          // Hand the zip to the system's default archive app (double-click semantics).
          { label: tx("Open Patch"), run: () => void openWithSystemApp(result.zipPath) },
          {
            label: tx("Open Patch Folder"),
            // Reveal only *selects* a path in its parent folder (on Windows it opens the
            // parent of a directory): navigate into the patch folder instead.
            run: () => void openDirectory(result.packageDir ?? directoryOf(result.zipPath)),
          },
        ],
      });
      if (result.missingClassCount > 0) {
        notifications().notify({
          level: "warning",
          title: tx("Some classes were not found"),
          body: formatMessage(tx("{count} Java sources have no compiled class and were skipped."), {
            count: result.missingClassCount,
          }),
          group: "tools",
          key: "yonyouPatch.missingClasses",
        });
      }
    } catch (e) {
      setExportError(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  }

  const sourceMode = request.kind === "sources";
  const showOptions = !sourceMode;
  const title = tx(TITLES[request.kind]);

  return (
    <Dialog
      open
      title={title}
      onClose={() => !busy && close()}
      width={1040}
      maxHeight={860}
      buttons={[
        {
          label: tx("Export"),
          role: "default",
          disabled: !canExport,
          onClick: () => void submit(),
        },
        { label: tx("Cancel"), role: "cancel", disabled: busy, onClick: close },
      ]}
    >
      <div className={styles.dialog}>
        {loadError ? (
          <div className={styles.error} role="alert">
            {loadError}
          </div>
        ) : !plan ? (
          <div className={styles.loading}>
            <Spinner />
          </div>
        ) : (
          <>
            {rows.length > 150 && (
              <div className={styles.warning} role="status">
                <T>More than 150 files; exporting may take a while.</T>
              </div>
            )}
            <div className={styles.toolbar}>
              <span className={styles.summary}>
                <T>Selected</T> {rows.length} · <T>Classes</T> {counts.present} · <T>Missing</T>{" "}
                {counts.missing + counts.unmapped} · <T>Copied</T> {counts.copy}
                {plan.excluded > 0 && (
                  <>
                    {" "}
                    · <T>Excluded</T> {plan.excluded}
                  </>
                )}
              </span>
              <span className={styles.actions}>
                <Button variant="secondary" onClick={() => selectAll(true)}>
                  <T>Select All</T>
                </Button>
                <Button variant="secondary" onClick={() => selectAll(false)}>
                  <T>Deselect All</T>
                </Button>
              </span>
            </div>
            {request.kind === "idoc" && (
              <div className={styles.search}>
                <div className={styles.searchTitle}>
                  <T>Search and add to export list</T>
                </div>
                <div className={styles.searchRow}>
                  <div className={styles.searchControl}>
                    <Input
                      id="yonyou-search-keyword"
                      value={searchKeyword}
                      placeholder={tx("File name or text in files")}
                      onChange={(e) => setSearchKeyword(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          e.preventDefault();
                          void doSearch();
                        }
                      }}
                    />
                  </div>
                  <Select
                    value={searchScope}
                    options={[
                      { value: "project", label: tx("Current project") },
                      { value: "dir", label: tx("Directory") },
                    ]}
                    onChange={(value) => setSearchScope(value === "dir" ? "dir" : "project")}
                    aria-label={tx("Scope")}
                  />
                  <Select
                    value={searchMode}
                    options={[
                      { value: "name", label: tx("File name") },
                      { value: "content", label: tx("File content") },
                    ]}
                    onChange={(value) => setSearchMode(value === "content" ? "content" : "name")}
                    aria-label={tx("Match")}
                  />
                  <Button variant="secondary" disabled={searching} onClick={() => void doSearch()}>
                    <T>Search</T>
                  </Button>
                </div>
                {searchScope === "dir" && (
                  <div className={styles.searchRow}>
                    <div className={styles.searchControl}>
                      <Input
                        id="yonyou-search-dir"
                        value={searchDir}
                        mono
                        placeholder={tx("Search directory")}
                        onChange={(e) => setSearchDir(e.target.value)}
                      />
                    </div>
                    <Button variant="secondary" onClick={() => void browseSearchDir()}>
                      <T>Browse…</T>
                    </Button>
                  </div>
                )}
                <div className={styles.searchOps}>
                  <Button variant="secondary" disabled={!searchHits?.length} onClick={() => setAllSearch(true)}>
                    <T>Select All</T>
                  </Button>
                  <Button variant="secondary" disabled={!searchHits?.length} onClick={() => setAllSearch(false)}>
                    <T>Deselect All</T>
                  </Button>
                  <Button
                    variant="secondary"
                    disabled={!searchHits?.length || searching}
                    onClick={() => void addSearchHits()}
                  >
                    <T>Add to export list</T>
                  </Button>
                  <Button variant="secondary" onClick={() => void importPatchList()}>
                    <T>Import Patch List</T>
                  </Button>
                  <Button variant="secondary" onClick={() => void clearList()}>
                    <T>Clear Patch List</T>
                  </Button>
                  {searchStatus && (
                    <span className={styles.muted} role="status">
                      {searchStatus}
                    </span>
                  )}
                </div>
                {searchHits && searchHits.length > 0 && (
                  <div className={styles.searchResults}>
                    <table className={styles.table}>
                      <thead>
                        <tr>
                          <th aria-label={tx("Include")} />
                          {!sourceMode && (
                            <>
                              <th>
                                <T>Module</T>
                              </th>
                              <th>
                                <T>Service</T>
                              </th>
                            </>
                          )}
                          <th>
                            <T>File</T>
                          </th>
                          <th>
                            <T>Path</T>
                          </th>
                        </tr>
                      </thead>
                      <tbody>
                        {searchHits.map((hit) => (
                          <tr key={hit.path} className={searchChecked.has(hit.path) ? styles.checked : undefined}>
                            <td>
                              <Checkbox
                                checked={searchChecked.has(hit.path)}
                                disabled={!hit.applicable}
                                onChange={(on) => toggleSearch(hit.path, on)}
                                aria-label={formatMessage(tx("Add {file} to the export list"), { file: hit.fileName })}
                              />
                            </td>
                            {!sourceMode && (
                              <>
                                <td>{hit.module}</td>
                                <td>{servicesLabel(hit)}</td>
                              </>
                            )}
                            <td className={styles.fileCell}>{hit.fileName}</td>
                            <td className={styles.targetCell} title={hit.path}>
                              {hit.path}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </div>
            )}
            <div className={styles.tableWrap}>
              <table className={styles.table}>
                <thead>
                  <tr>
                    <th aria-label={tx("Include")} />
                    {!sourceMode &&
                      (request.kind === "fbip" ? (
                        <>
                          <th>
                            <T>Project</T>
                          </th>
                          <th>
                            <T>Module</T>
                          </th>
                        </>
                      ) : (
                        <>
                          <th>
                            <T>Module</T>
                          </th>
                          <th>
                            <T>Service</T>
                          </th>
                        </>
                      ))}
                    <th>
                      <T>File</T>
                    </th>
                    <th>{sourceMode ? <T>Zip path</T> : <T>Target</T>}</th>
                    {!sourceMode && (
                      <th>
                        <T>Status</T>
                      </th>
                    )}
                  </tr>
                </thead>
                <tbody>
                  {rows.map((row) => (
                    <PatchTableRow
                      key={row.path}
                      row={row}
                      checked={checked.has(row.path)}
                      sourceMode={sourceMode}
                      projectFirst={request.kind === "fbip"}
                      onToggle={(on) => toggle(row.path, on)}
                    />
                  ))}
                </tbody>
              </table>
            </div>

            <div className={styles.options}>
              <div className={styles.field}>
                <label className={styles.label} htmlFor="yonyou-export-dir">
                  <T>Export directory</T>
                </label>
                <div className={styles.control}>
                  <Input id="yonyou-export-dir" value={exportDir} mono onChange={(e) => setExportDir(e.target.value)} />
                </div>
                <Button variant="secondary" onClick={() => void browse()}>
                  <T>Browse…</T>
                </Button>
              </div>

              {sourceMode ? (
                <div className={styles.field}>
                  <label className={styles.label} htmlFor="yonyou-zip-name">
                    <T>Zip file name</T>
                  </label>
                  <div className={styles.control}>
                    <Input
                      id="yonyou-zip-name"
                      value={zipName}
                      placeholder={namePreview}
                      onChange={(e) => setZipName(e.target.value)}
                    />
                  </div>
                </div>
              ) : (
                <>
                  <div className={styles.field}>
                    <label className={styles.label} htmlFor="yonyou-jira">
                      <T>JIRA</T>
                    </label>
                    <div className={styles.control}>
                      <Input id="yonyou-jira" value={jira} onChange={(e) => setJira(e.target.value)} />
                    </div>
                    <label className={styles.label} htmlFor="yonyou-remark">
                      <T>Remark</T>
                    </label>
                    <div className={styles.control}>
                      <Input id="yonyou-remark" value={remark} onChange={(e) => setRemark(e.target.value)} />
                    </div>
                  </div>
                  <div className={styles.field}>
                    <label className={styles.label} htmlFor="yonyou-developer">
                      <T>Developer</T>
                    </label>
                    <div className={styles.control}>
                      <Input id="yonyou-developer" value={developer} onChange={(e) => setDeveloper(e.target.value)} />
                    </div>
                    <label className={styles.label} htmlFor="yonyou-version">
                      <T>Version</T>
                    </label>
                    <div className={styles.control}>
                      <Input id="yonyou-version" value={version} onChange={(e) => setVersion(e.target.value)} />
                    </div>
                  </div>
                </>
              )}
            </div>

            {showOptions && (
              <div className={styles.options}>
                <div className={styles.checks}>
                  <Checkbox checked={includeSources} onChange={setIncludeSources} label={tx("Include Java sources")} />
                  {request.kind === "idoc" && (
                    <>
                      <Checkbox
                        checked={format === "springBoot"}
                        onChange={(on) => setFormat(on ? "springBoot" : "war")}
                        label={tx("Spring Boot jar layout (BOOT-INF)")}
                      />
                      <Checkbox
                        checked={createFrontendFolder}
                        onChange={setCreateFrontendFolder}
                        label={tx("Create front-end patch folder")}
                      />
                    </>
                  )}
                </div>

                {request.kind === "idoc" && (
                  <>
                    <div className={styles.checks}>
                      <Checkbox
                        checked={toolPackage}
                        onChange={setToolPackage}
                        label={tx("Export FBIP tool-type patch package")}
                      />
                    </div>
                    {toolPackage && (
                      <div className={styles.field}>
                        <span className={styles.label}>
                          <T>Patch type</T>
                        </span>
                        <div className={styles.control}>
                          <Select
                            value={patchType}
                            options={PATCH_TYPES.map((value) => ({ value, label: toolTypeLabel(value) }))}
                            onChange={setPatchType}
                            aria-label={tx("Patch type")}
                          />
                        </div>
                        <span className={styles.label}>
                          <T>Priority</T>
                        </span>
                        <div className={styles.control}>
                          <Select
                            value={priority}
                            options={PATCH_PRIORITIES.map((value) => ({ value, label: toolPriorityLabel(value) }))}
                            onChange={setPriority}
                            aria-label={tx("Priority")}
                          />
                        </div>
                        <label className={styles.label} htmlFor="yonyou-provider">
                          <T>Provider</T>
                        </label>
                        <div className={styles.control}>
                          <Input id="yonyou-provider" value={provider} onChange={(e) => setProvider(e.target.value)} />
                        </div>
                        <label className={styles.label} htmlFor="yonyou-department">
                          <T>Department</T>
                        </label>
                        <div className={styles.control}>
                          <Input
                            id="yonyou-department"
                            value={department}
                            onChange={(e) => setDepartment(e.target.value)}
                          />
                        </div>
                      </div>
                    )}
                    <div className={styles.checks}>
                      <Checkbox checked={upgradeJar} onChange={setUpgradeJar} label={tx("Upgrade jar")} />
                      {IDOC_SERVICES.map((service) => (
                        <Checkbox
                          key={service}
                          checked={libServices.has(service)}
                          disabled={!upgradeJar}
                          onChange={(on) => toggleLibService(service, on)}
                          label={service}
                        />
                      ))}
                    </div>
                  </>
                )}
              </div>
            )}

            <div className={styles.preview}>
              <T>Patch name</T>
              <code>{namePreview}</code>
              {request.kind === "idoc" && createFrontendFolder && (
                <span className={styles.muted}>{frontendFolderName(nameInput, stamp)}</span>
              )}
            </div>
            {exportError && (
              <div className={styles.error} role="alert">
                {exportError}
              </div>
            )}
          </>
        )}
      </div>
    </Dialog>
  );
}

const TOOL_TYPE_LABELS: Record<string, string> = {
  BUG修复补丁: "Bug fix",
  新增功能补丁: "New feature",
  适应性补丁: "Compatibility",
  多语言补丁: "Multilingual",
  升级补丁: "Upgrade",
  文档补丁: "Documentation",
  诊断补丁: "Diagnostics",
};

function toolTypeLabel(value: string): string {
  const label = TOOL_TYPE_LABELS[value];
  return label ? tx(label) : value;
}

function toolPriorityLabel(value: string): string {
  return value === "安全漏洞补丁" ? tx("Security fix") : tx("High priority");
}

function servicesLabel(row: PatchRow): string {
  return row.shared ? tx("All services") : row.services.join(", ");
}

function statusClass(status: PatchRow["status"]): string | undefined {
  switch (status) {
    case "present":
      return styles.present;
    case "missing":
      return styles.missing;
    case "unmapped":
      return styles.unmapped;
    case "notProject":
      return styles.notProject;
    case "copy":
      return styles.copy;
  }
}

function PatchTableRow({
  row,
  checked,
  sourceMode,
  projectFirst,
  onToggle,
}: {
  row: PatchRow;
  checked: boolean;
  sourceMode: boolean;
  projectFirst: boolean;
  onToggle: (checked: boolean) => void;
}) {
  const services = servicesLabel(row);
  const status = tx(statusLabel(row.status));
  return (
    <tr className={checked ? styles.checked : undefined}>
      <td>
        <Checkbox
          checked={checked}
          disabled={!row.applicable}
          onChange={onToggle}
          aria-label={formatMessage(tx("Add {file} to the patch"), { file: row.fileName })}
        />
      </td>
      {!sourceMode && projectFirst && (
        <>
          <td>{services}</td>
          <td>{row.module}</td>
        </>
      )}
      {!sourceMode && !projectFirst && (
        <>
          <td>{row.module}</td>
          <td>{services}</td>
        </>
      )}
      <td className={styles.fileCell}>{row.fileName}</td>
      <td className={styles.targetCell} title={row.targetPath}>
        {row.targetPath}
      </td>
      {!sourceMode && (
        <td className={statusClass(row.status)}>
          {status}
          {row.detail && <span className={styles.muted}> {row.detail}</span>}
        </td>
      )}
    </tr>
  );
}
