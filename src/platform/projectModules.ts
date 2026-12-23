import { call, commands } from "./ipc";
import { ipcPath, isSameOrInside } from "./paths";
import { validateProjectStructure, type ProjectStructureValid } from "./languageSettings";

/** New modules belong to the current project, never to a sibling or an ancestor. */
export function isModuleLocation(root: string, path: string): boolean {
  const base = ipcPath(root).replace(/\/+$/, "");
  const target = ipcPath(path).replace(/\/+$/, "");
  return target !== base && isSameOrInside(target, base) && !target.split("/").some((s) => s === "." || s === "..");
}

export function withNewModule(raw: unknown, root: string, path: string, jdk = ""): ProjectStructureValid {
  if (!isModuleLocation(root, path)) throw new Error("Create the module inside the opened project");
  const ps = validateProjectStructure(raw);
  const key = ipcPath(path).slice(ipcPath(root).replace(/\/+$/, "").length + 1);
  return {
    ...ps,
    modules: {
      ...ps.modules,
      [key]: ps.modules[key] ?? {
        jdk,
        languageLevel: "",
        compilerOutput: "",
        testCompilerOutput: "",
        dependencies: [],
      },
    },
  };
}

/**
 * The `src/{client,public,private}` source roots of an NCC (FBIP) module tree: the
 * folder's own trio plus each component subfolder's — what the plugin's
 * `NCCModuleBuilder.setupRootModel` and `createNCCComponent` commit to the IDEA
 * module. Only a folder with a module descriptor (`META-INF/module.xml` or
 * `component.xml`) counts, so an unrelated `src/client` stays unmarked.
 */
export async function nccSourceRoots(dir: string): Promise<string[]> {
  const entryKind = async (p: string) => {
    try {
      return await call(commands.fsEntryKind(p));
    } catch {
      return null;
    }
  };
  const isFile = async (p: string) => (await entryKind(p)) === "file";
  if (!(await isFile(`${dir}/META-INF/module.xml`)) && !(await isFile(`${dir}/component.xml`))) return [];
  const bases = [dir];
  try {
    for (const entry of await call(commands.fsReadDir(dir))) {
      const kind = entry.kind === "symlink" ? entry.targetKind : entry.kind;
      if (kind === "dir") bases.push(`${dir}/${entry.name}`);
    }
  } catch {
    // The module's own trio still counts.
  }
  const candidates = bases.flatMap((base) => ["client", "public", "private"].map((sub) => `${base}/src/${sub}`));
  const kinds = await Promise.all(candidates.map(entryKind));
  return candidates.filter((_, i) => kinds[i] === "dir");
}

/** The NCC source roots of `roots` (absolute, under `root`) merged into a structure. */
export function addNccSourceRoots(raw: unknown, root: string, roots: readonly string[]): ProjectStructureValid {
  const ps = validateProjectStructure(raw);
  const base = ipcPath(root).replace(/\/+$/, "");
  const rel = roots
    .map((r) => ipcPath(r).replace(/\/+$/, ""))
    .filter((r) => r.startsWith(`${base}/`))
    .map((r) => r.slice(base.length + 1));
  if (!rel.length) return ps;
  return { ...ps, sourceRoots: [...new Set([...ps.sourceRoots, ...rel])] };
}

/** Link a generated build so code intelligence and the build tools load the child too. */
export function moduleBuildFiles(root: string, path: string, files: readonly string[]) {
  if (!isModuleLocation(root, path)) throw new Error("Create the module inside the opened project");
  const dir = ipcPath(path);
  return {
    maven: files.includes("pom.xml") ? `${dir}/pom.xml` : null,
    gradle: files.some((f) =>
      ["build.gradle", "build.gradle.kts", "settings.gradle", "settings.gradle.kts"].includes(f),
    )
      ? dir
      : null,
  };
}
