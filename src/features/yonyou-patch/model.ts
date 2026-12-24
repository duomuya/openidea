/**
 * Yonyou patch export: persisted dialog defaults and the patch-name preview (the
 * backend generates the exported name with the same rules).
 */
import type { PatchFormat, PatchKind, PatchNameInput, RowStatus } from "@/platform/ipc";

type ExportKind = PatchKind;

export interface PatchSettings {
  exportDir: string;
  developer: string;
  version: string;
  format: PatchFormat;
  includeSources: boolean;
  createFrontendFolder: boolean;
  toolPackage: boolean;
  provider: string;
  department: string;
  patchType: string;
  priority: string;
  /** NCC Home remembered by the decompiler / auth / multi-language tools. */
  nccHome: string;
  nccOutputDir: string;
  authOutputDir: string;
  /** Front-end patch dialog fields. */
  frontendRoot: string;
  frontendCommandType: "predefined" | "custom";
  frontendCommandValue: string;
  frontendCustomCommand: string;
  frontendJira: string;
  frontendRemark: string;
  frontendDeveloper: string;
  frontendVersion: string;
  frontendExportDir: string;
}

const SETTINGS_KEY = "openidea.yonyouPatch.settings.v1";

const DEFAULT_SETTINGS: PatchSettings = {
  exportDir: "",
  developer: "",
  version: "v1.0",
  format: "war",
  includeSources: true,
  createFrontendFolder: false,
  toolPackage: false,
  provider: "",
  department: "1",
  patchType: "BUG修复补丁",
  priority: "高危补丁",
  nccHome: "",
  nccOutputDir: "",
  authOutputDir: "",
  frontendRoot: "",
  frontendCommandType: "predefined",
  frontendCommandValue: "",
  frontendCustomCommand: "npm run build",
  frontendJira: "",
  frontendRemark: "",
  frontendDeveloper: "",
  frontendVersion: "v1.0",
  frontendExportDir: "",
};

export function loadSettings(): PatchSettings {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(SETTINGS_KEY) ?? "null");
    if (!raw || typeof raw !== "object") return { ...DEFAULT_SETTINGS };
    return { ...DEFAULT_SETTINGS, ...(raw as Partial<PatchSettings>) };
  } catch {
    return { ...DEFAULT_SETTINGS };
  }
}

export function saveSettings(settings: PatchSettings) {
  try {
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
  } catch {
    // Storage full or disabled: the next dialog starts from the defaults.
  }
}

/** Merges `patch` into the persisted settings. */
export function updateSettings(patch: Partial<PatchSettings>) {
  saveSettings({ ...loadSettings(), ...patch });
}

export const PATCH_TYPES = [
  "BUG修复补丁",
  "新增功能补丁",
  "适应性补丁",
  "多语言补丁",
  "升级补丁",
  "文档补丁",
  "诊断补丁",
] as const;

export const PATCH_PRIORITIES = ["高危补丁", "安全漏洞补丁"] as const;

const pad = (value: number, width = 2) => String(value).padStart(width, "0");

/** `yyyyMMddHHmm` for the local time `date` (FBIP names, source exports). */
export function minuteStamp(date: Date): string {
  return `${date.getFullYear()}${pad(date.getMonth() + 1)}${pad(date.getDate())}${pad(date.getHours())}${pad(date.getMinutes())}`;
}

/** `yyyyMMddHHmmss` / `yyyyMMddHHmmssSSS` for the local time `date`. */
export function compactStamp(date: Date, millis: boolean): string {
  const base = `${minuteStamp(date)}${pad(date.getSeconds())}`;
  return millis ? `${base}${pad(date.getMilliseconds(), 3)}` : base;
}

/** The patch name the dialog previews; the export uses the backend's same rule. */
export function previewName(kind: ExportKind, input: PatchNameInput, stamp = new Date()): string {
  // Millisecond stamps, as the backend builds them (name.rs): two exports within one
  // minute must not overwrite each other.
  if (kind === "sources") return `source_export_${compactStamp(stamp, true)}`;
  if (kind === "fbip") {
    return [
      "patch_fbip" + input.version.trim(),
      compactStamp(stamp, true),
      input.jira.trim(),
      input.remark.trim(),
      input.developer.trim(),
    ]
      .filter((part) => part !== "")
      .join("_");
  }
  return [
    `YGD_${compactStamp(stamp, true)}`,
    input.jira.trim(),
    input.remark.trim(),
    input.developer.trim(),
    input.version.trim(),
  ]
    .filter(Boolean)
    .join("_");
}

/** `YGD_{stamp}_前端补丁_{fields}`: the folder created beside the backend patch. */
export function frontendFolderName(input: PatchNameInput, stamp = new Date()): string {
  return [
    `YGD_${compactStamp(stamp, true)}_前端补丁`,
    input.jira.trim(),
    input.remark.trim(),
    input.developer.trim(),
    input.version.trim(),
  ]
    .filter(Boolean)
    .join("_");
}

export function statusLabel(status: RowStatus): string {
  switch (status) {
    case "present":
      return "Class found";
    case "missing":
      return "Class not found";
    case "unmapped":
      return "Not mapped";
    case "copy":
      return "Copied as is";
    case "notProject":
      return "Not an iDOC project";
  }
}

export interface PlanCounts {
  present: number;
  missing: number;
  copy: number;
  unmapped: number;
  notProject: number;
}

export function countRows(rows: readonly { status: RowStatus }[]): PlanCounts {
  const counts: PlanCounts = { present: 0, missing: 0, copy: 0, unmapped: 0, notProject: 0 };
  for (const row of rows) counts[row.status] += 1;
  return counts;
}
