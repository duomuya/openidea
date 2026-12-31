/**
 * Yonyou patch export (FBIP 8.2 / iDOC 电子会计档案 / project sources / front-end patch),
 * smart paste, patch list and the NCC tools (decompiler, auth files, multi-language finder,
 * common decompiler): actions, context menus, Tools menu entries and dialog hosts.
 */
import { getContext } from "@/platform/context";
import { formatMessage, tx } from "@/platform/i18n";
import { registerActions } from "@/platform/actions";
import { call, commands } from "@/platform/ipc";
import { useProject } from "@/platform/project";
import {
  changesViewSelection,
  notifications,
  projectViewSelection,
  registerCommitMenuGroup,
  registerMenuGroup,
  registerMenuSlotItem,
  registerOverlay,
} from "@/workbench/contributions";
import { confirm } from "@/workbench/messages";
import type { MenuItem } from "@/ui";
import { CompileProgressHost } from "./CompileProgress";
import { PatchDialogHost } from "./PatchDialog";
import { ToolsDialogsHost } from "./ToolsDialogs";
import { commitTargets, exportFromGit } from "./git";
import { addToPatchList, clearPatchList, loadPatchList } from "./patchList";
import { smartPaste } from "./smartPaste";
import { openPatchDialog, recompileAndOpen } from "./store";
import {
  openAuthDialog,
  openCommonDecompilerDialog,
  openFrontendDialog,
  openMultiLangDialog,
  openNccDialog,
} from "./toolsStore";

const CATEGORY = "Yonyou Patch";

/** Files an action works on: the menu argument, else the focused selection. */
function actionPaths(arg: unknown): string[] {
  if (typeof arg === "string" && arg) return [arg];
  if (Array.isArray(arg)) {
    const paths = arg.filter((value): value is string => typeof value === "string" && value !== "");
    if (paths.length) return paths;
  }
  const project = projectViewSelection();
  if (project.length) return project;
  const changes = changesViewSelection();
  if (changes.length) return changes;
  const editorPath = getContext().editorPath;
  return typeof editorPath === "string" ? [editorPath] : [];
}

function withPaths(run: (paths: string[]) => void | Promise<void>) {
  return ({ arg }: { arg?: unknown }) => {
    const paths = actionPaths(arg);
    if (!paths.length) {
      notifications().notify({
        level: "info",
        title: tx("Select files in the Project view or Commit window first"),
        group: "tools",
        key: "yonyouPatch.noSelection",
      });
      return;
    }
    return run(paths);
  };
}

function reportError(title: string, e: unknown) {
  notifications().notify({
    level: "error",
    title: tx(title),
    body: tx(e instanceof Error ? e.message : String(e)),
    group: "tools",
  });
}

async function openFrontendPatchDialog() {
  const projectRoot = useProject.getState().project?.root ?? "";
  let detectedRoot = "";
  if (projectRoot) {
    const info = await call(commands.patchFrontendInfo(projectRoot)).catch(() => null);
    if (info?.hasPackageJson) detectedRoot = projectRoot;
  }
  openFrontendDialog(detectedRoot);
}

function registerYonyouPatchActions(): () => void {
  return registerActions([
    {
      id: "yonyouPatch.exportIdoc",
      title: tx("Export iDOC Patch…"),
      description: tx("Packages changed iDOC sources into a deployable patch zip"),
      category: CATEGORY,
      keywords: ["yonyou", "idoc", "patch", "cloudrecord", "补丁", "电档"],
      run: withPaths((paths) => openPatchDialog("idoc", paths)),
    },
    {
      id: "yonyouPatch.exportFbip",
      title: tx("Export FBIP 8.2 Patch…"),
      description: tx("Packages changed FBIP 8.2 sources into a deployable patch zip"),
      category: CATEGORY,
      keywords: ["yonyou", "fbip", "patch", "补丁"],
      run: withPaths((paths) => openPatchDialog("fbip", paths)),
    },
    {
      id: "yonyouPatch.exportSources",
      title: tx("Export Project Sources…"),
      description: tx("Zips the selected files keeping the project's folder structure"),
      category: CATEGORY,
      keywords: ["yonyou", "export", "zip", "sources", "源文件"],
      run: withPaths((paths) => openPatchDialog("sources", paths)),
    },
    {
      id: "yonyouPatch.recompileIdoc",
      title: tx("Recompile and Export iDOC Patch…"),
      description: tx("Recompiles the selected Java files, then opens the iDOC patch dialog"),
      category: CATEGORY,
      keywords: ["yonyou", "idoc", "incremental", "recompile", "增量", "补丁"],
      run: withPaths((paths) => recompileAndOpen("idoc", paths)),
    },
    {
      id: "yonyouPatch.exportFrontend",
      title: tx("Export iDOC Front-end Patch…"),
      description: tx("Runs the front-end build command and packages the build output as the iDOC front-end patch"),
      category: CATEGORY,
      keywords: ["yonyou", "idoc", "frontend", "npm", "前端", "补丁"],
      run: () => openFrontendPatchDialog(),
    },
    {
      id: "yonyouPatch.smartPaste",
      title: tx("Smart Paste Java Class"),
      description: tx(
        "Reads Java source from the clipboard and creates its package folders under the selected directory",
      ),
      category: CATEGORY,
      keywords: ["yonyou", "paste", "java", "智能粘贴"],
      run: async ({ arg }: { arg?: unknown }) => {
        const paths = actionPaths(arg);
        if (paths.length !== 1) {
          notifications().notify({
            level: "info",
            title: tx("Select one directory in the Project view first"),
            group: "tools",
            key: "yonyouPatch.smartPasteSelection",
          });
          return;
        }
        await smartPaste(paths[0]!);
      },
    },
    {
      id: "yonyouPatch.exportIdocFromGit",
      title: tx("Export iDOC Patch from Git Log…"),
      description: tx("Packages files changed by the selected Git commits into an iDOC patch"),
      category: CATEGORY,
      keywords: ["yonyou", "idoc", "patch", "git", "commit", "补丁", "提交"],
      run: ({ arg }: { arg?: unknown }) => exportFromGit("idoc", commitTargets(arg)),
    },
    {
      id: "yonyouPatch.exportFbipFromGit",
      title: tx("Export FBIP 8.2 Patch from Git Log…"),
      description: tx("Packages files changed by the selected Git commits into an FBIP 8.2 patch"),
      category: CATEGORY,
      keywords: ["yonyou", "fbip", "patch", "git", "commit", "补丁", "提交"],
      run: ({ arg }: { arg?: unknown }) => exportFromGit("fbip", commitTargets(arg)),
    },
    {
      id: "yonyouPatch.exportSourcesFromGit",
      title: tx("Export Project Sources from Git Log…"),
      description: tx("Zips files changed by the selected Git commits keeping the project's folders"),
      category: CATEGORY,
      keywords: ["yonyou", "export", "zip", "sources", "git", "源文件", "提交"],
      run: ({ arg }: { arg?: unknown }) => exportFromGit("sources", commitTargets(arg)),
    },
    {
      id: "yonyouPatch.addToPatchList",
      title: tx("Add to Patch List"),
      description: tx("Adds the selected files to the patch list for a later export"),
      category: CATEGORY,
      keywords: ["yonyou", "patch", "list", "补丁清单"],
      run: withPaths(async (paths) => {
        try {
          const result = await addToPatchList(paths);
          notifications().notify({
            level: "info",
            title:
              result.added > 0
                ? formatMessage(tx("Added {count} files to the patch list (total {total})"), {
                    count: result.added,
                    total: result.total,
                  })
                : tx("The selected files are already in the patch list"),
            body: formatMessage(tx("Patch list file: {path}"), { path: result.listFile }),
            group: "tools",
            key: "yonyouPatch.patchListAdded",
          });
        } catch (e) {
          reportError("Patch export failed", e);
        }
      }),
    },
    {
      id: "yonyouPatch.clearPatchList",
      title: tx("Clear Patch List"),
      description: tx("Clears the saved patch list"),
      category: CATEGORY,
      keywords: ["yonyou", "patch", "list", "清空", "补丁清单"],
      run: async () => {
        let list: string[];
        try {
          list = await loadPatchList();
        } catch (e) {
          reportError("Patch export failed", e);
          return;
        }
        if (list.length === 0) {
          notifications().notify({
            level: "info",
            title: tx("The patch list is already empty"),
            group: "tools",
            key: "yonyouPatch.patchListEmpty",
          });
          return;
        }
        const proceed = await confirm({
          title: tx("Clear Patch List"),
          message: formatMessage(tx("The patch list has {count} files. Clear it?"), { count: list.length }),
          ok: tx("Clear"),
        });
        if (!proceed) return;
        try {
          await clearPatchList();
        } catch (e) {
          reportError("Patch export failed", e);
          return;
        }
        notifications().notify({
          level: "info",
          title: tx("Patch list cleared"),
          group: "tools",
          key: "yonyouPatch.patchListCleared",
        });
      },
    },
    {
      id: "yonyouPatch.nccDecompiler",
      title: tx("NCC Decompiler"),
      description: tx("Decompiles jars and class directories under an NCC Home (8.0 nccloud / 8.1 fbip)"),
      category: CATEGORY,
      keywords: ["yonyou", "ncc", "decompile", "反编译"],
      run: () => openNccDialog(),
    },
    {
      id: "yonyouPatch.generateAuthFile",
      title: tx("Generate Auth File"),
      description: tx("Aggregates the config/action auth files of an NCC Home into AllActions.xml and AllActions_.xml"),
      category: CATEGORY,
      keywords: ["yonyou", "ncc", "auth", "鉴权"],
      run: () => openAuthDialog(),
    },
    {
      id: "yonyouPatch.multiLangFinder",
      title: tx("Multi-language Finder"),
      description: tx(
        "Searches and edits multi-language resources of an NCC Home (langlib jars, patch files, front-end JSON)",
      ),
      category: CATEGORY,
      keywords: ["yonyou", "ncc", "i18n", "lang", "多语"],
      run: () => openMultiLangDialog(),
    },
    {
      id: "yonyouPatch.commonDecompiler",
      title: tx("Common Decompiler"),
      description: tx("Single jar decompile, directory scan, or Spring Boot project restore"),
      category: CATEGORY,
      keywords: ["yonyou", "decompile", "springboot", "反编译"],
      run: () => openCommonDecompilerDialog(),
    },
  ]);
}

export function activate(): () => void {
  const disposers = [
    registerYonyouPatchActions(),
    registerOverlay({ id: "yonyouPatch.dialog", component: PatchDialogHost }),
    registerOverlay({ id: "yonyouPatch.tools", component: ToolsDialogsHost }),
    registerOverlay({ id: "yonyouPatch.compileProgress", component: CompileProgressHost }),
    // Tools menu, after the IDE's own entries (the slot plugins use too):
    // export commands and helpers, each as its own submenu like the context menus below.
    registerMenuSlotItem("pluginTools", {
      action: "yonyouPatch.tools.export",
      label: tx("Yonyou Patch Export"),
      verbatim: true,
    }),
    ...[
      ["yonyouPatch.exportIdoc", tx("Export iDOC Patch…")],
      ["yonyouPatch.exportFbip", tx("Export FBIP 8.2 Patch…")],
      ["yonyouPatch.exportSources", tx("Export Project Sources…")],
      ["yonyouPatch.recompileIdoc", tx("Recompile and Export iDOC Patch…")],
    ].map(([action, label]) =>
      registerMenuSlotItem("pluginTools/yonyouPatch.tools.export", { action: action!, label: label! }),
    ),
    registerMenuSlotItem("pluginTools", {
      action: "yonyouPatch.tools.utils",
      label: tx("Yonyou Tools"),
      verbatim: true,
    }),
    ...[
      ["yonyouPatch.nccDecompiler", tx("NCC Decompiler")],
      ["yonyouPatch.generateAuthFile", tx("Generate Auth File")],
      ["yonyouPatch.multiLangFinder", tx("Multi-language Finder")],
      ["yonyouPatch.commonDecompiler", tx("Common Decompiler")],
      ["yonyouPatch.clearPatchList", tx("Clear Patch List")],
    ].map(([action, label]) =>
      registerMenuSlotItem("pluginTools/yonyouPatch.tools.utils", { action: action!, label: label! }),
    ),
    registerMenuGroup({
      id: "yonyouPatch.menu",
      menus: ["projectView", "changes"],
      order: 55,
      items: (menu, { paths, dirs }) => {
        if (!paths.length) return [];
        const submenu: MenuItem[] = [
          { kind: "action", action: "yonyouPatch.exportFbip", arg: paths },
          { kind: "action", action: "yonyouPatch.exportIdoc", arg: paths },
          { kind: "action", action: "yonyouPatch.recompileIdoc", arg: paths },
        ];
        if (menu === "projectView") {
          submenu.push({ kind: "action", action: "yonyouPatch.exportFrontend" });
        }
        submenu.push({ kind: "action", action: "yonyouPatch.exportSources", arg: paths });
        if (menu === "projectView" && paths.length === 1 && dirs?.[0]) {
          submenu.push({ kind: "action", action: "yonyouPatch.smartPaste", arg: paths });
        }
        submenu.push(
          { kind: "separator" },
          { kind: "action", action: "yonyouPatch.addToPatchList", arg: paths },
          { kind: "action", action: "yonyouPatch.clearPatchList" },
        );
        return [
          {
            id: "yonyouPatch",
            label: tx("Yonyou Patch"),
            icon: "file-patch",
            submenu,
          },
        ];
      },
    }),
    registerCommitMenuGroup({
      id: "yonyouPatch.gitMenu",
      order: 55,
      items: (commits) => {
        if (!commits.length) return [];
        return [
          {
            id: "yonyouPatchGit",
            label: tx("Yonyou Patch"),
            icon: "file-patch",
            submenu: [
              { kind: "action", action: "yonyouPatch.exportFbipFromGit", arg: commits },
              { kind: "action", action: "yonyouPatch.exportIdocFromGit", arg: commits },
              { kind: "action", action: "yonyouPatch.exportSourcesFromGit", arg: commits },
            ],
          },
        ];
      },
    }),
  ];
  return () => disposers.reverse().forEach((d) => d());
}
