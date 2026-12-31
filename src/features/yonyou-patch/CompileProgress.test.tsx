import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { PatchPlan } from "@/platform/ipc";
import { CompileProgressHost } from "./CompileProgress";
import { recompileAndOpen, useCompileProgress, usePatchDialog } from "./store";

const mocks = vi.hoisted(() => ({ patchPlan: vi.fn(), buildCompileFile: vi.fn() }));

vi.mock("@tauri-apps/api/core", () => ({
  Channel: class {
    onmessage: unknown;
  },
}));
vi.mock("@/platform/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/platform/ipc")>();
  return {
    ...actual,
    commands: {
      ...actual.commands,
      patchPlan: mocks.patchPlan,
      buildCompileFile: mocks.buildCompileFile,
    },
  };
});

const row = (name: string): PatchPlan["rows"][number] => ({
  path: `/p/m/src/${name}`,
  fileName: name,
  module: "m",
  services: [],
  shared: false,
  targetPath: `/p/m/target/classes/${name.replace(".java", ".class")}`,
  status: "present",
  detail: "",
  applicable: true,
});

const plan: PatchPlan = {
  kind: "idoc",
  excluded: 0,
  rows: [row("A.java"), row("B.java"), row("C.java"), row("notes.txt")],
};

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  useCompileProgress.setState({ progress: null, cancelled: false });
  usePatchDialog.setState({ request: null });
});

describe("incremental compile progress", () => {
  it("shows how many files are compiled and which file is compiling", () => {
    useCompileProgress.setState({
      progress: { phase: "compile", done: 1, total: 3, file: "/p/m/src/B.java" },
      cancelled: false,
    });
    render(<CompileProgressHost />);
    expect(screen.getByText("Compiling 1 of 3 files")).toBeTruthy();
    expect(screen.getByText("B.java")).toBeTruthy();
    expect(screen.getByRole("progressbar").getAttribute("aria-valuenow")).toBe("33");
  });

  it("closing the progress dialog cancels it at once", () => {
    useCompileProgress.setState({
      progress: { phase: "compile", done: 0, total: 3, file: "/p/m/src/A.java" },
      cancelled: false,
    });
    render(<CompileProgressHost />);
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(useCompileProgress.getState().progress).toBeNull();
    expect(useCompileProgress.getState().cancelled).toBe(true);
  });

  it("reports progress per Java file and opens the export dialog only when done", async () => {
    mocks.patchPlan.mockResolvedValue({ status: "ok", data: plan });
    const seen: string[] = [];
    mocks.buildCompileFile.mockImplementation(async (file: string) => {
      const p = useCompileProgress.getState().progress;
      seen.push(`${p?.phase}:${p?.done}/${p?.total}:${p?.file === file}`);
      return { status: "ok", data: { success: true } };
    });
    await recompileAndOpen("idoc", ["/p/m/src/A.java"]);
    expect(seen).toEqual(["compile:0/3:true", "compile:1/3:true", "compile:2/3:true"]);
    expect(useCompileProgress.getState().progress).toBeNull();
    expect(usePatchDialog.getState().request?.kind).toBe("idoc");
  });

  it("stops compiling and skips the export dialog when the progress dialog is closed", async () => {
    mocks.patchPlan.mockResolvedValue({ status: "ok", data: plan });
    mocks.buildCompileFile.mockImplementation(async () => {
      useCompileProgress.getState().cancel();
      return { status: "ok", data: { success: true } };
    });
    await recompileAndOpen("idoc", ["/p/m/src/A.java"]);
    // The file already compiling finishes; the rest are skipped and no export dialog opens.
    expect(mocks.buildCompileFile).toHaveBeenCalledTimes(1);
    expect(useCompileProgress.getState().progress).toBeNull();
    expect(usePatchDialog.getState().request).toBeNull();
  });
});
