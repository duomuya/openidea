/**
 * The FBIP Home configuration dialog (the plugin's `NCHomeConfigForm`): the Home
 * path, the datasource editor (test connection, copy, delete, set as dev) and the
 * base datasource. Saving rewrites `home/ierp/bin/prop.xml` through `fbip_home_save`.
 */
import { useEffect, useState } from "react";
import { formatMessage, tx } from "@/platform/i18n";
import {
  call,
  commands,
  type DataSourceMeta,
  type DatabaseDriverInfo,
  type DriverInfo,
  type FbipHome,
} from "@/platform/ipc";
import { open as openFileDialog } from "@/platform/dialog";
import { ipcPath } from "@/platform/paths";
import { openWithSystemApp } from "@/platform/fileManager";
import { ask, confirm, showError } from "@/workbench/messages";
import { Button, Dialog, Input, Select, T, type SelectOption } from "@/ui";
import {
  isJdbcUrl,
  jdbcInfo,
  jdbcUrl,
  loadSettings,
  odbcUrl,
  parseAutoFormat,
  saveSettings,
  type DatasourceDraft,
} from "./model";
import { useFbipDialog } from "./store";
import styles from "./Fbip.module.css";

const EMPTY_DRAFT: DatasourceDraft = {
  name: "",
  oid: "",
  databaseType: "",
  driverClass: "",
  host: "",
  port: "",
  dbName: "",
  user: "",
  password: "",
};

/** `DatabaseDriverInfo.toString()`: the sub type when set, else the type. */
function displayOf(entry: DatabaseDriverInfo): string {
  return entry.databaseSubtype.trim() ? entry.databaseSubtype : entry.databaseType;
}

function driverEntry(drivers: DatabaseDriverInfo[], type: string): DatabaseDriverInfo | undefined {
  return drivers.find((d) => displayOf(d) === type || d.databaseType === type);
}

/** `ConfigUtil.getDatasourceInfoForModel`: the form fields → the five URL fields. */
function draftFromMeta(meta: DataSourceMeta): DatasourceDraft {
  let host = "";
  let port = "";
  let dbName = "";
  if (isJdbcUrl(meta.databaseUrl)) {
    const info = jdbcInfo(meta.databaseUrl);
    host = info?.host ?? "";
    port = info?.port ?? "";
    dbName = info?.database ?? "";
  } else {
    const colon = meta.databaseUrl.lastIndexOf(":");
    dbName = colon < 0 ? "" : meta.databaseUrl.slice(colon + 1);
  }
  return {
    name: meta.name,
    oid: meta.oidMark,
    databaseType: meta.databaseType,
    driverClass: meta.driverClass,
    host,
    port,
    dbName,
    user: meta.user,
    password: meta.password,
  };
}

/** `ConfigUtil.getDatasourceInfoForModel`: the form fields → a fresh `DataSourceMeta`. */
function metaFromDraft(draft: DatasourceDraft, drivers: DatabaseDriverInfo[]): DataSourceMeta {
  const entry = driverEntry(drivers, draft.databaseType);
  const info: DriverInfo | undefined =
    entry?.drivers.find((d) => d.driverClass === draft.driverClass) ?? entry?.drivers[0];
  const template = info?.driverUrl ?? "";
  const databaseUrl = template
    ? isJdbcUrl(template)
      ? jdbcUrl(template, draft.dbName, draft.host, draft.port)
      : odbcUrl(template, draft.dbName)
    : "";
  return {
    name: draft.name,
    oidMark: draft.oid,
    databaseUrl,
    user: draft.user,
    password: draft.password,
    driverClass: info?.driverClass ?? draft.driverClass,
    databaseType: draft.databaseType,
    maxCon: "50",
    minCon: "1",
    dataSourceClass: "nc.bs.mw.ejb.xares.IerpDataSource",
    xaDataSourceClass: "nc.bs.mw.ejb.xares.IerpXADataSource",
    conIncrement: "0",
    conInUse: "0",
    conIdle: "0",
    isBase: false,
  };
}

/** The default port of a driver URL template (`DriverClassNameListener`). */
function defaultPort(info: DriverInfo | undefined): string | undefined {
  if (!info || !isJdbcUrl(info.driverUrl)) return undefined;
  return jdbcInfo(info.driverUrl)?.port ?? "";
}

function errorText(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/** Name field of the `ask` prompt (the plugin's input dialog for 数据源迁移 / copy). */
function PromptInput({ on }: { on: (value: string) => void }) {
  const [value, setValue] = useState("");
  return (
    <Input
      value={value}
      autoFocus
      aria-label={tx("Name")}
      onChange={(e) => {
        setValue(e.target.value);
        on(e.target.value);
      }}
    />
  );
}

interface Status {
  text: string;
  kind: "ok" | "warn" | "error";
}

export function HomeConfigDialog() {
  const close = useFbipDialog((s) => s.close);
  const [settings] = useState(loadSettings);
  const [homePath, setHomePath] = useState(settings.homePath);
  const [home, setHome] = useState<FbipHome | null>(null);
  const [metas, setMetas] = useState<DataSourceMeta[]>([]);
  const [selected, setSelected] = useState(settings.selectedDatasource);
  const [base, setBase] = useState(settings.baseDatasource);
  const [draft, setDraft] = useState<DatasourceDraft>(EMPTY_DRAFT);
  const [autoText, setAutoText] = useState("");
  const [status, setStatus] = useState<Status | null>(null);
  const [busy, setBusy] = useState(false);

  /** Reads the Home and points the editor at `select` / `base` (falling back sanely). */
  async function loadHome(path: string, opts?: { select?: string; base?: string }): Promise<FbipHome | null> {
    const trimmed = path.trim();
    if (!trimmed) {
      setHome(null);
      setMetas([]);
      return null;
    }
    try {
      const loaded = await call(commands.fbipHomeLoad(trimmed));
      const list = loaded.prop.datasources;
      const has = (name: string) => list.some((d) => d.name === name);
      setHome(loaded);
      setMetas(list);
      const select =
        opts?.select && has(opts.select)
          ? opts.select
          : has(selected)
            ? selected
            : has("design")
              ? "design"
              : (list[0]?.name ?? "");
      const baseName =
        opts?.base && has(opts.base)
          ? opts.base
          : has(base)
            ? base
            : (list.find((d) => d.isBase)?.name ?? (has("design") ? "design" : select));
      setSelected(select);
      setBase(baseName);
      const meta = list.find((d) => d.name === select);
      setDraft(meta ? draftFromMeta(meta) : EMPTY_DRAFT);
      setAutoText("");
      if (!loaded.valid) {
        setStatus({ text: tx("home/ierp/bin/prop.xml was not found in this directory"), kind: "warn" });
      }
      return loaded;
    } catch (e) {
      setStatus({ text: errorText(e), kind: "error" });
      setHome(null);
      setMetas([]);
      return null;
    }
  }

  useEffect(() => {
    if (settings.homePath.trim()) void loadHome(settings.homePath);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- load the saved Home once on open
  }, []);

  const canEdit = !!home?.valid;

  async function browse() {
    const picked = await openFileDialog({ directory: true, defaultPath: homePath || undefined });
    if (typeof picked !== "string") return;
    const path = ipcPath(picked);
    setHomePath(path);
    setStatus(null);
    await loadHome(path, { select: undefined, base: undefined });
  }

  function patchDraft(patch: Partial<DatasourceDraft>) {
    setDraft((d) => ({ ...d, ...patch }));
  }

  function onDatasourceChange(name: string) {
    // The plugin re-fills the form from the saved list; unsaved edits are discarded.
    const meta = metas.find((d) => d.name === name);
    setSelected(name);
    setDraft(meta ? draftFromMeta(meta) : EMPTY_DRAFT);
    setAutoText("");
  }

  function onTypeChange(type: string) {
    const entry = driverEntry(home?.drivers ?? [], type);
    const info = entry?.drivers[0];
    const port = defaultPort(info);
    setDraft((d) => ({
      ...d,
      databaseType: type,
      driverClass: info?.driverClass ?? "",
      ...(port === undefined ? {} : { port }),
    }));
  }

  function onDriverChange(driverClass: string) {
    const entry = driverEntry(home?.drivers ?? [], draft.databaseType);
    const info = entry?.drivers.find((d) => d.driverClass === driverClass);
    const port = defaultPort(info);
    setDraft((d) => ({ ...d, driverClass, ...(port === undefined ? {} : { port }) }));
  }

  function onAutoChange(text: string) {
    setAutoText(text);
    const parsed = parseAutoFormat(text);
    if (parsed) patchDraft(parsed);
  }

  /** `saveDatasourceInfo`: write the list + security datasource, then re-read the form. */
  async function persist(next: DataSourceMeta[], security: string, selectName: string, baseOverride?: string) {
    const effBase = baseOverride ?? base;
    const flagged = next.map((m) => ({ ...m, isBase: m.name === effBase }));
    await call(commands.fbipHomeSave(homePath.trim(), flagged, security));
    if (baseOverride) setBase(baseOverride);
    await loadHome(homePath.trim(), { select: selectName, base: effBase });
  }

  async function testConnection() {
    if (busy || !canEdit) return;
    setBusy(true);
    setStatus({ text: tx("Testing connection…"), kind: "ok" });
    try {
      const meta = metaFromDraft(draft, home?.drivers ?? []);
      const version = await call(commands.fbipHomeTestConnection(homePath.trim(), meta));
      setStatus({ text: formatMessage(tx("Connection succeeded: {version}"), { version }), kind: "ok" });
    } catch (e) {
      setStatus({ text: errorText(e), kind: "error" });
    } finally {
      setBusy(false);
    }
  }

  async function setDesign() {
    if (busy || !canEdit) return;
    setBusy(true);
    try {
      const meta = metaFromDraft({ ...draft, name: "design" }, home?.drivers ?? []);
      const replaced = metas.map((m) => (m.name === "design" ? meta : m));
      const next = replaced.some((m) => m.name === "design") ? replaced : [...replaced, meta];
      await persist(next, "design", "design");
      setStatus({ text: tx("Datasource saved"), kind: "ok" });
    } catch (e) {
      setStatus({ text: errorText(e), kind: "error" });
    } finally {
      setBusy(false);
    }
  }

  async function copyDatasource() {
    if (busy || !canEdit) return;
    let entered = "";
    const answer = await ask({
      title: tx("Copy datasource"),
      body: <PromptInput on={(v) => (entered = v)} />,
      buttons: [{ id: "ok", label: tx("OK"), primary: true }],
    });
    if (answer.button !== "ok") return;
    const name = entered.trim();
    if (!name) {
      await showError(tx("Copy datasource"), tx("Enter the new datasource name."));
      return;
    }
    setBusy(true);
    try {
      const meta = metaFromDraft({ ...draft, name }, home?.drivers ?? []);
      const next = metas.filter((m) => m.name !== name).concat(meta);
      await persist(next, name, name);
      setStatus({ text: formatMessage(tx("Datasource copied to {name}"), { name }), kind: "ok" });
    } catch (e) {
      setStatus({ text: errorText(e), kind: "error" });
    } finally {
      setBusy(false);
    }
  }

  async function deleteDatasource() {
    if (busy || !canEdit) return;
    if (selected === "design") {
      await showError(tx("Delete datasource"), tx("The design datasource cannot be deleted."));
      return;
    }
    const ok = await confirm({
      title: tx("Delete datasource"),
      message: formatMessage(tx("Delete the datasource {name}?"), { name: selected }),
      ok: tx("Delete"),
    });
    if (!ok) return;
    setBusy(true);
    try {
      const next = metas.filter((m) => m.name !== selected);
      const effBase = base === selected ? "design" : base;
      await persist(next, "design", "design", effBase);
      setStatus({ text: tx("Datasource deleted"), kind: "ok" });
    } catch (e) {
      setStatus({ text: errorText(e), kind: "error" });
    } finally {
      setBusy(false);
    }
  }

  /** 确定 / 应用 (`OKListener` / `ApplyListener`): save, rebuild the classpath if the Home moved. */
  async function save(closeAfter: boolean) {
    if (busy) return;
    const trimmed = homePath.trim();
    if (!trimmed) {
      await showError(tx("FBIP Home Configuration"), tx("Choose the NCC Home root directory."));
      return;
    }
    if (!home?.valid) {
      setStatus({ text: tx("home/ierp/bin/prop.xml was not found in this directory"), kind: "error" });
      return;
    }
    setBusy(true);
    try {
      const meta = metaFromDraft(draft, home.drivers);
      const replaced = metas.map((m) => (m.name === meta.name ? meta : m));
      const next = replaced.some((m) => m.name === meta.name) ? replaced : [...replaced, meta];
      await persist(next, meta.name, meta.name);
      saveSettings({ homePath: trimmed, selectedDatasource: meta.name, baseDatasource: base });
      if (trimmed !== settings.homePath) {
        const libraries = await call(commands.fbipUpdateClasspath(trimmed));
        setStatus({
          text: formatMessage(tx("Home saved, {count} libraries loaded"), { count: libraries.length }),
          kind: "ok",
        });
      } else {
        setStatus({ text: closeAfter ? tx("Datasources saved") : tx("Applied successfully"), kind: "ok" });
      }
      if (closeAfter) close();
    } catch (e) {
      setStatus({ text: errorText(e), kind: "error" });
    } finally {
      setBusy(false);
    }
  }

  const typeOptions: SelectOption[] = (home?.drivers ?? []).map((d) => {
    const value = displayOf(d);
    return { value, label: value };
  });
  const entry = driverEntry(home?.drivers ?? [], draft.databaseType);
  const driverOptions: SelectOption[] = (entry?.drivers ?? []).map((d) => ({
    value: d.driverClass,
    label: d.driverClass,
  }));
  const datasourceOptions: SelectOption[] = metas.map((m) => ({ value: m.name, label: m.name }));
  const baseOptions: SelectOption[] = metas.map((m) => ({ value: m.name, label: m.name }));
  const disabled = busy || !canEdit;

  return (
    <Dialog
      open
      modeless
      title={tx("FBIP Home Configuration")}
      onClose={close}
      width={820}
      maxHeight={720}
      buttons={[
        { label: tx("OK"), role: "default", onClick: () => void save(true) },
        { label: tx("Cancel"), role: "cancel", onClick: close },
        { label: tx("Apply"), role: "extra", onClick: () => void save(false) },
      ]}
    >
      <div className={styles.body}>
        <div className={styles.warning}>
          <T>Never set the Home directory in a production or test environment</T>
        </div>

        <div className={styles.section}>
          <div className={styles.sectionTitle}>
            <T>Home</T>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>NCC Home root</T>
            </span>
            <div className={styles.grow2}>
              <Input value={homePath} mono readOnly aria-label={tx("NCC Home root")} />
            </div>
            <Button variant="secondary" onClick={() => void browse()}>
              <T>Browse…</T>
            </Button>
            <Button variant="secondary" disabled={!homePath} onClick={() => void openWithSystemApp(homePath)}>
              <T>Open Home</T>
            </Button>
          </div>
          {home && !home.valid ? (
            <div className={styles.errorBox}>
              <T>home/ierp/bin/prop.xml was not found in this directory</T>
            </div>
          ) : null}
        </div>

        <div className={styles.section}>
          <div className={styles.sectionTitle}>
            <T>Datasource configuration</T>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Datasource</T>
            </span>
            <div className={styles.grow}>
              <Select
                value={selected || null}
                options={datasourceOptions}
                onChange={onDatasourceChange}
                disabled={disabled || metas.length === 0}
                aria-label={tx("Datasource")}
              />
            </div>
            <Button variant="secondary" disabled={disabled} onClick={() => void setDesign()}>
              <T>Set as dev datasource</T>
            </Button>
            <Button variant="secondary" disabled={disabled || busy} onClick={() => void testConnection()}>
              <T>Test connection</T>
            </Button>
            <Button variant="secondary" disabled={disabled} onClick={() => void copyDatasource()}>
              <T>Copy…</T>
            </Button>
            <Button
              variant="secondary"
              disabled={disabled || selected === "design"}
              onClick={() => void deleteDatasource()}
            >
              <T>Delete</T>
            </Button>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Database type</T>
            </span>
            <div className={styles.grow}>
              <Select
                value={draft.databaseType || null}
                options={typeOptions}
                onChange={onTypeChange}
                disabled={disabled}
                searchable
                aria-label={tx("Database type")}
              />
            </div>
            <span className={styles.labelSmall}>
              <T>Driver class</T>
            </span>
            <div className={styles.grow2}>
              <Select
                value={draft.driverClass || null}
                options={driverOptions}
                onChange={onDriverChange}
                disabled={disabled || driverOptions.length === 0}
                searchable
                aria-label={tx("Driver class")}
              />
            </div>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Address</T>
            </span>
            <div className={styles.grow}>
              <Input
                value={draft.host}
                mono
                disabled={disabled}
                aria-label={tx("Address")}
                onChange={(e) => patchDraft({ host: e.target.value })}
              />
            </div>
            <span className={styles.labelSmall}>
              <T>Port</T>
            </span>
            <div className={styles.grow}>
              <Input
                value={draft.port}
                mono
                disabled={disabled}
                aria-label={tx("Port")}
                onChange={(e) => patchDraft({ port: e.target.value })}
              />
            </div>
            <span className={styles.labelSmall}>
              <T>Database name</T>
            </span>
            <div className={styles.grow}>
              <Input
                value={draft.dbName}
                mono
                disabled={disabled}
                aria-label={tx("Database name")}
                onChange={(e) => patchDraft({ dbName: e.target.value })}
              />
            </div>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>OID mark</T>
            </span>
            <div className={styles.grow}>
              <Input
                value={draft.oid}
                mono
                disabled={disabled}
                aria-label={tx("OID mark")}
                onChange={(e) => patchDraft({ oid: e.target.value })}
              />
            </div>
            <span className={styles.labelSmall}>
              <T>User</T>
            </span>
            <div className={styles.grow}>
              <Input
                value={draft.user}
                disabled={disabled}
                aria-label={tx("User")}
                onChange={(e) => patchDraft({ user: e.target.value })}
              />
            </div>
            <span className={styles.labelSmall}>
              <T>Password</T>
            </span>
            <div className={styles.grow}>
              <Input
                value={draft.password}
                type="password"
                disabled={disabled}
                aria-label={tx("Password")}
                onChange={(e) => patchDraft({ password: e.target.value })}
              />
            </div>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Auto format</T>
            </span>
            <div className={styles.grow2}>
              <Input
                value={autoText}
                mono
                disabled={disabled}
                placeholder="user/password@host:port/db"
                aria-label={tx("Auto format")}
                onChange={(e) => onAutoChange(e.target.value)}
              />
            </div>
          </div>
        </div>

        <div className={styles.section}>
          <div className={styles.sectionTitle}>
            <T>Base datasource configuration</T>
          </div>
          <div className={styles.row}>
            <span className={styles.label}>
              <T>Base datasource</T>
            </span>
            <div className={styles.grow}>
              <Select
                value={base || null}
                options={baseOptions}
                onChange={setBase}
                disabled={disabled || baseOptions.length === 0}
                aria-label={tx("Base datasource")}
              />
            </div>
          </div>
        </div>

        {status ? (
          <div
            className={`${styles.status} ${status.kind === "ok" ? styles.ok : status.kind === "warn" ? styles.warn : styles.error}`}
          >
            {status.text}
          </div>
        ) : null}
      </div>
    </Dialog>
  );
}
