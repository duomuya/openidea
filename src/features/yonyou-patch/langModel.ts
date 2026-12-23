/** Front-end view helpers of a multi-language resource (mirror of the backend's LangSource). */
import type { LangSource } from "@/platform/ipc";

function segments(source: LangSource): string[] {
  const path = source.relativePath.replace(/\\/g, "/").replace(/^\/+/, "");
  return path === "" ? [] : path.split("/");
}

export function langResmodule(source: LangSource): string {
  const parts = segments(source);
  if (parts.length === 0) return "";
  if (source.kind === "front") return parts[0] ?? "";
  const index = source.kind === "patch" ? 3 : 2;
  return parts[index] ?? "";
}

export function langLanguageType(source: LangSource): string {
  const parts = segments(source);
  if (parts.length === 0) return "";
  if (source.kind === "front") return parts[4] ?? "";
  const index = source.kind === "patch" ? 2 : 1;
  return parts[index] ?? "";
}

export function langStrLanguageType(source: LangSource): string {
  switch (langLanguageType(source)) {
    case "simpchn":
      return "简体";
    case "tradchn":
      return "繁体";
    case "english":
      return "英文";
    default:
      return langLanguageType(source);
  }
}

export function langFileName(source: LangSource): string {
  const parts = segments(source);
  return parts.length === 0 ? "" : parts[parts.length - 1]!;
}

export function langDisplayPath(source: LangSource): string {
  if (source.kind === "front" && source.file) return source.file;
  return source.relativePath;
}

export function langDisplayName(source: LangSource): string {
  if (source.kind === "jar" && source.jar) {
    const jarName = source.jar.replace(/\\/g, "/").split("/").pop() ?? "";
    return `${jarName}!${source.relativePath}`;
  }
  return langDisplayPath(source);
}

/** Save target: jar entries become a HOME patch, others save in place. */
export function langSaveTarget(source: LangSource, home: string): string {
  if (source.kind !== "jar") {
    return source.file ?? `${home.replace(/\/+$/, "")}/${source.relativePath}`;
  }
  const base = home.replace(/\\/g, "/").replace(/\/+$/, "");
  return `${base}/resources/lang/${langLanguageType(source)}/${langResmodule(source)}/${langFileName(source)}`;
}

/** 0-based line number + line text at `path` (uses the backend path separators as given). */
export function parentDir(path: string): string {
  const normalized = path.replace(/\\/g, "/");
  const index = normalized.lastIndexOf("/");
  return index > 0 ? normalized.slice(0, index) : normalized;
}
