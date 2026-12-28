/**
 * FBIP developer studio: Home configuration, NCC patch export, project scaffolding,
 * copy-to-Home actions, the Home classpath rescan and the middleware / heavy-client
 * launches — actions, menus and the dialog host (the IntelliJ plugin's FBIP tools).
 */
import { getContext } from "@/platform/context";
import { formatMessage, tx } from "@/platform/i18n";
import { registerActions, executeAction } from "@/platform/actions";
import { call, commands, type RunConfig } from "@/platform/ipc";
import { saveUserConfigs, useRun } from "@/features/run/store";
import { ipcPath } from "@/platform/paths";
import { useProject } from "@/platform/project";
import {
  changesViewSelection,
  notifications,
  projectViewSelection,
  registerMenuGroup,
  registerMenuSlotItem,
  registerOverlay,
} from "@/workbench/contributions";
import type { MenuItem } from "@/ui";
import { FbipDialogHost } from "./Dialogs";
import { initFbipDecorations, refreshFbipDecoration } from "./decorations";
import { loadSettings, markModuleSourceRoots } from "./model";
import { openCreateComponentDialog, openCreateModuleDialog, openHomeDialog, openPatchDialog } from "./store";

const CATEGORY = "FBIP";

/**
 * Files an action works on: the menu argument, else the active editor's file, else the
 * project view / changes selection. The project root is the container, not a module: when
 * it is what is selected (the tree keeps it selected from the moment the project opens,
 * or the user right-clicks it), the open editor file is the current one instead —
 * exporting then collects that file's FBIP module rather than every file of the project
 * under the root's name. An explicit selection of a module folder is honored as is.
 */
function actionPaths(arg: unknown): string[] {
  const editorPath = getContext().editorPath;
  const editor = typeof editorPath === "string" && editorPath ? [editorPath] : [];
  const root = (useProject.getState().project?.root ?? "").replace(/\\/g, "/").replace(/\/+$/, "");
  const isProjectRoot = (p: string) =>
    !!root && p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase() === root.toLowerCase();
  const fromArg =
    typeof arg === "string" && arg
      ? [arg]
      : Array.isArray(arg)
        ? arg.filter((value): value is string => typeof value === "string" && value !== "")
        : [];
  if (fromArg.length) {
    if (fromArg.length === 1 && isProjectRoot(fromArg[0]!) && editor.length && !isProjectRoot(editor[0]!))
      return editor;
    return fromArg;
  }
  if (editor.length) return editor;
  const project = projectViewSelection();
  if (project.length && !project.every(isProjectRoot)) return project;
  const changes = changesViewSelection();
  return changes.length ? changes : project;
}

function withPaths(run: (paths: string[]) => void | Promise<void>) {
  return ({ arg }: { arg?: unknown }) => {
    const paths = actionPaths(arg);
    if (!paths.length) {
      notifications().notify({
        level: "info",
        title: tx("Select files in the Project view first"),
        group: "fbip",
        key: "fbip.noSelection",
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
    group: "fbip",
  });
}

/**
 * The launch essentials that identify a generated configuration's shape: its kind, whether
 * the classpath is the `${classpath}` placeholder or an explicit list, and which starter
 * the command line names (NCStarter / StartDirectServer / JStarter).
 */
function launchShape(c: RunConfig): string {
  const starter = c.args.some((a) => a.includes("NCStarter"))
    ? "ncstarter"
    : c.args.some((a) => a.includes("ufmiddle.start."))
      ? "direct"
      : c.args.some((a) => a.includes("JStarter"))
        ? "jstarter"
        : "other";
  return `${c.kind}:${c.args.includes("${classpath}") ? "ph" : "x"}:${starter}`;
}

/** The VM options of a JVM command line (`java <options> -cp …`): the arguments before `-cp`. */
function vmOptionsOf(c: RunConfig): string[] {
  const cp = c.args.indexOf("-cp");
  return cp > 0 ? c.args.slice(0, cp) : [];
}

/**
 * A generated configuration whose launch shape changed (the old ones carried the plugin's
 * `StartDirectServer` with a full-home classpath, or `uap.hotwebs` with a directory path
 * instead of a webapp list — the middleware then serves nothing): replace such a
 * configuration with the fresh one. A configuration of the same shape keeps the user's
 * edits — comparing the shape, not the kind alone, so the NCStarter launch is not
 * replaced every start and the direct-debug launch is not mistaken for the old
 * StartDirectServer one. A configuration that lost its VM options is replaced too: saving
 * the form before the params carried them rebuilt the command line without them.
 */
async function repairStaleLaunchConfig(fresh: RunConfig): Promise<void> {
  const saved = useRun.getState().configs.find((c) => c.id === fresh.id);
  if (!saved) return;
  const stale =
    launchShape(saved) !== launchShape(fresh) ||
    (vmOptionsOf(fresh).length > 0 && vmOptionsOf(saved).length === 0) ||
    saved.args.some((a) => a.startsWith("-Duap.hotwebs=") && /[\\/]/.test(a.slice("-Duap.hotwebs=".length)));
  if (!stale) return;
  await saveUserConfigs(
    useRun.getState().configs.map((c) => (c.id === fresh.id ? { ...fresh, name: saved.name, detected: false } : c)),
  );
}

/**
 * NC takes minutes to finish starting (module deployment, services, Tomcat, webapps),
 * and the URL only answers at the end: say so up front, then report readiness with
 * the address instead of leaving the user guessing.
 */
async function announceMiddlewareStartup(home: string) {
  const info = await call(commands.fbipHomeLoad(home)).catch(() => null);
  const port = Number(info?.prop.domain?.port ?? 0);
  if (!port) return;
  const url = `http://127.0.0.1:${port}/fbip/resources/uap/rbac/login/main/index.html`;
  notifications().notify({
    level: "info",
    title: tx("FBIP Middleware is starting"),
    body: tx("NC takes several minutes to finish starting; you will be notified when it is ready."),
    group: "fbip",
    key: "fbip.middlewareStarting",
  });
  void call(commands.fbipWaitServer(port, 900)).then((ready) => {
    notifications().notify({
      level: ready ? "info" : "warning",
      title: ready ? tx("FBIP Middleware is ready") : tx("FBIP Middleware is still starting"),
      body: ready ? url : tx("The server did not answer within 15 minutes; check the Run console and the Home logs."),
      group: "fbip",
      key: "fbip.middlewareReady",
    });
  });
}

/**
 * Debug for the middleware: the Home's launch runs NCStarter, whose server JVM listens for
 * JDWP on port 5005, so the debugger attaches to that port once it is listening — a
 * debug-launch of the starter itself would not reach the server it spawns.
 */
async function attachMiddlewareDebugger(name: string): Promise<void> {
  notifications().notify({
    level: "info",
    title: tx("Attaching the debugger to FBIP Middleware"),
    body: tx("The server JVM listens for JDWP on port 5005; the debugger attaches when it starts."),
    group: "fbip",
    key: "fbip.middlewareAttach",
  });
  const listening = await call(commands.fbipWaitPort(5005, 120)).catch(() => false);
  if (!listening) {
    notifications().notify({
      level: "warning",
      title: tx("Cannot attach the debugger"),
      body: tx("Port 5005 did not open within 2 minutes; use Attach to Process once the server is up."),
      group: "fbip",
      key: "fbip.middlewareAttach",
    });
    return;
  }
  await executeAction("debug.attach", { name, module: "", hostName: "127.0.0.1", port: 5005 });
}

/** The configured Home, or a notification telling the user to configure one. */
function requireHome(): string | null {
  const home = loadSettings().homePath.trim();
  if (!home) {
    notifications().notify({
      level: "error",
      title: tx("Configure the FBIP Home first"),
      group: "fbip",
      key: "fbip.noHome",
    });
    return null;
  }
  return home;
}

function registerFbipActions(): () => void {
  return registerActions([
    {
      id: "fbip.homeConfig",
      title: tx("FBIP Home Configuration…"),
      description: tx("Configures the NCC Home path and its datasources (prop.xml)"),
      category: CATEGORY,
      keywords: ["fbip", "yonyou", "home", "datasource", "数据源", "配置"],
      run: () => openHomeDialog(),
    },
    {
      id: "fbip.exportPatch",
      title: tx("Export NCC Patch…"),
      description: tx("Packages the selected files into an NCC patch zip (installpatch/packmetadata/readme)"),
      category: CATEGORY,
      keywords: ["fbip", "yonyou", "patch", "补丁", "导出"],
      run: withPaths((paths) => openPatchDialog(paths)),
    },
    {
      id: "fbip.createModule",
      title: tx("Create FBIP Project…"),
      description: tx("Creates an FBIP module directory with META-INF, resources and src folders"),
      category: CATEGORY,
      keywords: ["fbip", "yonyou", "module", "create", "项目", "模块"],
      run: () => openCreateModuleDialog(),
    },
    {
      id: "fbip.createComponent",
      title: tx("Create FBIP Component…"),
      description: tx("Creates the component tree (client/private/public) under the selected module"),
      category: CATEGORY,
      keywords: ["fbip", "yonyou", "component", "create", "组件"],
      run: withPaths((paths) => openCreateComponentDialog(paths)),
    },
    {
      id: "fbip.convertProject",
      title: tx("Convert to FBIP Project"),
      description: tx("Gives the project the FBIP skeleton (module.xml, src folders) and updates the Home classpath"),
      category: CATEGORY,
      keywords: ["fbip", "yonyou", "convert", "render", "module.xml", "转换"],
      run: async () => {
        if (!useProject.getState().project?.root) {
          notifications().notify({
            level: "info",
            title: tx("Open a project first"),
            group: "fbip",
            key: "fbip.noProject",
          });
          return;
        }
        try {
          const converted = await call(commands.fbipConvertProject());
          await markModuleSourceRoots(converted.path);
          const home = loadSettings().homePath.trim();
          let count = 0;
          if (home) count = (await call(commands.fbipUpdateClasspath(home))).length;
          await refreshFbipDecoration();
          notifications().notify({
            level: "info",
            title: tx("Converted to an FBIP project"),
            body: home
              ? formatMessage(tx("Loaded {count} Home libraries"), { count })
              : tx("Configure the FBIP Home first"),
            group: "fbip",
            key: "fbip.convert",
          });
        } catch (e) {
          reportError("Convert to FBIP Project failed", e);
        }
      },
    },
    {
      id: "fbip.copyToHome",
      title: tx("Copy Auth/upm/rest Files to Home"),
      description: tx("Copies yyconfig modules and the selected upm/rest metadata files into the Home"),
      category: CATEGORY,
      keywords: ["fbip", "yonyou", "yyconfig", "upm", "rest", "copy", "复制"],
      run: withPaths(async (paths) => {
        const home = requireHome();
        if (!home) return;
        try {
          const result = await call(commands.fbipCopyYyconfig(home, paths.map(ipcPath)));
          notifications().notify({
            level: "info",
            title: formatMessage(tx("Copied {dirs} yyconfig directories, {meta} upm/rest files"), {
              dirs: result.yyconfigDirs,
              meta: result.metaFiles,
            }),
            body: result.metaTargets.length ? `${tx("Metadata targets")}: ${result.metaTargets.join(", ")}` : undefined,
            group: "fbip",
            key: "fbip.copyYyconfig",
          });
        } catch (e) {
          reportError("Copy to Home failed", e);
        }
      }),
    },
    {
      id: "fbip.copyResources",
      title: tx("Copy resources Files to Home"),
      description: tx("Copies every selected resources folder into home/resources"),
      category: CATEGORY,
      keywords: ["fbip", "yonyou", "resources", "copy", "复制"],
      run: withPaths(async (paths) => {
        const home = requireHome();
        if (!home) return;
        try {
          const result = await call(commands.fbipCopyResources(home, paths.map(ipcPath)));
          notifications().notify({
            level: "info",
            title: formatMessage(tx("Copied {count} resources directories to the Home"), {
              count: result.resourcesDirs,
            }),
            group: "fbip",
            key: "fbip.copyResources",
          });
        } catch (e) {
          reportError("Copy to Home failed", e);
        }
      }),
    },
    {
      id: "fbip.updateClasspath",
      title: tx("Update Home Classpath"),
      description: tx("Rescans the Home jars into the project's library list"),
      category: CATEGORY,
      keywords: ["fbip", "yonyou", "classpath", "library", "类路径"],
      run: async () => {
        const home = requireHome();
        if (!home) return;
        try {
          const libraries = await call(commands.fbipUpdateClasspath(home));
          notifications().notify({
            level: "info",
            title: formatMessage(tx("Loaded {count} Home libraries"), { count: libraries.length }),
            group: "fbip",
            key: "fbip.updateClasspath",
          });
        } catch (e) {
          reportError("Update Home classpath failed", e);
        }
      },
    },
    {
      id: "fbip.startMiddleware",
      title: tx("Start FBIP Middleware (run, then debug)"),
      description: tx(
        "Starts the middleware (NCStarter) in the Run tool window, then attaches the debugger to port 5005",
      ),
      category: CATEGORY,
      keywords: ["fbip", "yonyou", "middleware", "start", "中间件", "启动"],
      run: async () => {
        const home = requireHome();
        if (!home) return;
        try {
          const config = await call(commands.fbipLaunch("server", home));
          // Keep it in Run Configurations (saved once, so edited arguments survive) and run it.
          await executeAction("run.createConfig", { config, edit: false });
          await repairStaleLaunchConfig(config);
          await executeAction("run.runConfig", { config, saved: true });
          await announceMiddlewareStartup(home);
          await attachMiddlewareDebugger(config.name);
        } catch (e) {
          reportError("Start middleware failed", e);
        }
      },
    },
    {
      id: "fbip.debugMiddleware",
      title: tx("Debug FBIP Middleware"),
      description: tx(
        "Starts the middleware (StartDirectServer) with the debugger attached, as the IntelliJ plugin does",
      ),
      category: CATEGORY,
      keywords: ["fbip", "yonyou", "middleware", "debug", "中间件", "调试", "直接调试"],
      run: async () => {
        const home = requireHome();
        if (!home) return;
        try {
          // `${classpath}` resolves from the module: refresh the Home libraries first so
          // the launch sees the current jars (as "Start FBIP Heavy Client" does).
          await call(commands.fbipUpdateClasspath(home)).catch(() => {});
          const config = await call(commands.fbipLaunch("server-debug", home));
          // Keep it in Run Configurations (saved once, so edited arguments survive) and debug it.
          await executeAction("run.createConfig", { config, edit: false });
          await repairStaleLaunchConfig(config);
          // java-debug launches the JVM itself with the debugger attached from the first
          // instruction — one session whose Stop is the server (the plugin's ServerDebugAction).
          await executeAction("run.debugConfig", { config, saved: true });
          await announceMiddlewareStartup(home);
        } catch (e) {
          reportError("Debug FBIP Middleware failed", e);
        }
      },
    },
    {
      id: "fbip.startClient",
      title: tx("Start FBIP Heavy Client"),
      description: tx("Starts the heavy client (JStarter) against the Home's domain address"),
      category: CATEGORY,
      keywords: ["fbip", "yonyou", "client", "start", "重量端", "启动"],
      run: async () => {
        const home = requireHome();
        if (!home) return;
        try {
          // The run configuration resolves its classpath from the module (`${classpath}`);
          // refresh it first so the Home libraries are what the server sees.
          await call(commands.fbipUpdateClasspath(home)).catch(() => {});
          const config = await call(commands.fbipLaunch("client", home));
          // Keep it in Run Configurations (saved once, so edited arguments survive) and run it.
          await executeAction("run.createConfig", { config, edit: false });
          await repairStaleLaunchConfig(config);
          // Debug: java-debug launches the JVM itself (breakpoints work) and the saved
          // configuration keeps a plain Run button for starting without a debugger.
          await executeAction("run.debugConfig", { config, saved: true });
        } catch (e) {
          reportError("Start client failed", e);
        }
      },
    },
  ]);
}

export function activate(): () => void {
  const disposers = [
    registerFbipActions(),
    initFbipDecorations(),
    registerOverlay({ id: "fbip.dialog", component: FbipDialogHost }),
    // Tools menu: the same grouping as the context menus below, as two submenus
    // (`pluginTools/<parent action>` renders the children under the parent).
    registerMenuSlotItem("pluginTools", {
      action: "fbip.tools.project",
      label: tx("FBIP Patch & Project"),
      verbatim: true,
    }),
    ...[
      ["fbip.exportPatch", tx("Export NCC Patch…")],
      ["fbip.createModule", tx("Create FBIP Project…")],
      ["fbip.createComponent", tx("Create FBIP Component…")],
      ["fbip.convertProject", tx("Convert to FBIP Project")],
      ["fbip.copyToHome", tx("Copy Auth/upm/rest Files to Home")],
      ["fbip.copyResources", tx("Copy resources Files to Home")],
    ].map(([action, label]) =>
      registerMenuSlotItem("pluginTools/fbip.tools.project", { action: action!, label: label! }),
    ),
    registerMenuSlotItem("pluginTools", {
      action: "fbip.tools.middleware",
      label: tx("FBIP Middleware"),
      verbatim: true,
    }),
    ...[
      ["fbip.homeConfig", tx("FBIP Home Configuration…")],
      ["fbip.updateClasspath", tx("Update Home Classpath")],
      ["fbip.startMiddleware", tx("Start FBIP Middleware (run, then debug)")],
      ["fbip.debugMiddleware", tx("Debug FBIP Middleware")],
      ["fbip.startClient", tx("Start FBIP Heavy Client")],
    ].map(([action, label]) =>
      registerMenuSlotItem("pluginTools/fbip.tools.middleware", { action: action!, label: label! }),
    ),
    registerMenuGroup({
      id: "fbip.menu",
      menus: ["projectView", "changes"],
      order: 56,
      items: (menu, { paths }) => {
        if (!paths.length) return [];
        const submenu: MenuItem[] = [
          { kind: "action", action: "fbip.exportPatch", arg: paths },
          { kind: "action", action: "fbip.createModule" },
          { kind: "action", action: "fbip.createComponent", arg: paths },
          { kind: "action", action: "fbip.convertProject" },
          { kind: "separator" },
          { kind: "action", action: "fbip.copyToHome", arg: paths },
          { kind: "action", action: "fbip.copyResources", arg: paths },
          { kind: "separator" },
          { kind: "action", action: "fbip.updateClasspath" },
          { kind: "action", action: "fbip.startMiddleware" },
          { kind: "action", action: "fbip.debugMiddleware" },
          { kind: "action", action: "fbip.startClient" },
        ];
        return [
          {
            id: "fbip",
            label: menu === "projectView" ? tx("FBIP Project Tools") : tx("FBIP"),
            icon: "package",
            submenu,
          },
        ];
      },
    }),
  ];
  return () => disposers.reverse().forEach((d) => d());
}
