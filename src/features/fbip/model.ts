/**
 * FBIP developer studio: persisted dialog defaults (the plugin's `NCHomeConfigVO`
 * project-level settings), the JDBC URL helpers of the Home config dialog and the
 * source-root marking every scaffold shares.
 */
import { call, commands } from "@/platform/ipc";
import { addNccSourceRoots, nccSourceRoots } from "@/platform/projectModules";
import { useProject } from "@/platform/project";

/**
 * The plugin marks `src/{client,public,private}` as source roots when it creates a
 * module or component (`NCCModuleBuilder` / `createNCCComponent`); without that the
 * folders are plain directories and the Java sources under them never compile or
 * navigate. Best effort: the scaffold itself already succeeded.
 */
export async function markModuleSourceRoots(moduleDir: string): Promise<void> {
  const root = useProject.getState().project?.root;
  if (!root) return;
  try {
    const roots = await nccSourceRoots(moduleDir);
    if (!roots.length) return;
    const settings = await commands.settingsGet();
    const structure = addNccSourceRoots(settings.projectStructure, root, roots);
    const updated = await call(commands.settingsSet("project", "projectStructure", JSON.stringify(structure)));
    useProject.setState({ settings: updated });
  } catch {
    // Best effort: the module is created either way.
  }
}

/** Fields of the Home config dialog's datasource editor (the plugin's `getDatasourceInfoForModel`). */
export interface DatasourceDraft {
  name: string;
  oid: string;
  databaseType: string;
  driverClass: string;
  host: string;
  port: string;
  dbName: string;
  user: string;
  password: string;
}

export interface FbipSettings {
  /** The configured NCC home (`home/ierp/bin/prop.xml` lives inside it). */
  homePath: string;
  /** The last selected datasource of the Home config dialog. */
  selectedDatasource: string;
  /** The base (基准库) datasource name. */
  baseDatasource: string;
  /** NCC patch dialog defaults (the plugin's `exportPatchPath` / provider / department). */
  exportPath: string;
  provider: string;
  department: string;
}

const SETTINGS_KEY = "openidea.fbip.settings.v1";

const DEFAULTS: FbipSettings = {
  homePath: "",
  selectedDatasource: "design",
  baseDatasource: "design",
  exportPath: "",
  provider: "yonyou",
  department: "1",
};

export function loadSettings(): FbipSettings {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "null");
    if (!raw || typeof raw !== "object") return { ...DEFAULTS };
    return { ...DEFAULTS, ...(raw as Partial<FbipSettings>) };
  } catch {
    return { ...DEFAULTS };
  }
}

export function saveSettings(patch: Partial<FbipSettings>): FbipSettings {
  const next = { ...loadSettings(), ...patch };
  try {
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(next));
  } catch {
    // Storage full or disabled: the next dialog starts from the defaults.
  }
  return next;
}

/** The plugin's `ToolUtils.isJDBCUrl`: false only for the ODBC shape `a:b:c`. */
export function isJdbcUrl(url: string): boolean {
  const parts = url.split(":");
  return !(parts.length === 3 && parts.every((p) => p !== ""));
}

/**
 * `ToolUtils.getJDBCInfo`: `(host, port, database)` of a JDBC URL — the position after the
 * first `//` or `@`, the optional `:port`, then the name before the next `=:/`.
 */
export function jdbcInfo(url: string): { host: string; port: string; database: string } | null {
  const slash = url.indexOf("//");
  const at = url.indexOf("@");
  // The first marker the Java `find()` lands on: the smaller of the two ends.
  const ends = [slash >= 0 ? slash + 2 : -1, at >= 0 ? at + 1 : -1].filter((n) => n > 0);
  if (ends.length === 0) return null;
  const rest = url.slice(Math.min(...ends));
  const hostEnd = rest.search(/[:;]/);
  if (hostEnd <= 0) return null;
  const host = rest.slice(0, hostEnd);
  let pos = hostEnd;
  let port = "";
  const portMatch = rest.slice(pos).match(/^:(\d+)/);
  if (portMatch) {
    port = portMatch[1]!;
    pos += portMatch[0].length;
  }
  const sep = rest.slice(pos).search(/[=:/]/);
  if (sep < 0) return null;
  const dbStart = pos + sep + 1;
  const dbEndRel = rest.slice(dbStart).search(/[<;]/);
  const database = dbEndRel < 0 ? rest.slice(dbStart) : rest.slice(dbStart, dbStart + dbEndRel);
  if (!database) return null;
  return { host, port, database };
}

/**
 * `ToolUtils.getJDBCUrl`: rebuilds `example` around new host / port / database (the
 * segment after the port is kept — never the old host — and the query string survives).
 * Mirrors `ide_fbip::home::jdbc_url`, whose vectors come from the plugin itself.
 */
export function jdbcUrl(example: string, database: string, host: string, port: string): string {
  const at = example.lastIndexOf("@");
  const slashes = example.lastIndexOf("//");
  const marker = Math.max(slashes >= 0 ? slashes + 2 : -1, at >= 0 ? at + 1 : -1);
  if (marker <= 0) return example;
  const prefix = example.slice(0, marker);
  const rest = example.slice(marker);
  const hostEndRaw = rest.search(/[:;]/);
  const hostEnd = hostEndRaw < 0 ? rest.length : hostEndRaw;
  if (hostEnd === 0) return example;
  let pos = hostEnd;
  let portPart = "";
  const portMatch = rest.slice(pos).match(/^:(\d+)/);
  if (portMatch) {
    portPart = portMatch[0];
    pos += portPart.length;
  }
  const sepRel = rest.slice(pos).search(/[=:/]/);
  if (sepRel < 0) return example;
  const sep = pos + sepRel;
  const dbStart = sep + 1;
  const dbEndRel = rest.slice(dbStart).search(/[<;]/);
  const dbEnd = dbEndRel < 0 ? rest.length : dbStart + dbEndRel;
  const dbPart = rest.slice(dbStart, dbEnd);
  const tail = rest.slice(dbEnd);
  const q = dbPart.indexOf("?");
  const query = q >= 0 ? dbPart.slice(q) : "";
  return `${prefix}${host}${port ? `:${port}` : portPart}${rest.slice(pos, sep + 1)}${database}${query}${tail}`;
}

/** `ToolUtils.getODBCUrl`: replaces the segment after the last colon. */
export function odbcUrl(example: string, database: string): string {
  const index = example.lastIndexOf(":");
  return index < 0 ? database : example.slice(0, index + 1) + database;
}

/** `AutoFormatListener`: `user/pwd@ip:port/db` fills the five datasource fields. */
export function parseAutoFormat(
  text: string,
): { user: string; password: string; host: string; port: string; dbName: string } | null {
  const match = text.trim().match(/^(.*?)\/(.*?)@(.*?):(\d+)\/(.+)$/);
  if (!match) return null;
  return { user: match[1]!, password: match[2]!, host: match[3]!, port: match[4]!, dbName: match[5]! };
}
