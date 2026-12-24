import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { PatchPlan } from "@/platform/ipc";
import { useProject } from "@/platform/project";
import { openPatchDialog } from "./store";
import { PatchDialogHost } from "./PatchDialog";

const mocks = vi.hoisted(() => ({ patchPlan: vi.fn(), patchExport: vi.fn(), patchSearch: vi.fn() }));

vi.mock("@/platform/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/platform/ipc")>();
  return {
    ...actual,
    commands: {
      ...actual.commands,
      patchPlan: mocks.patchPlan,
      patchExport: mocks.patchExport,
      patchSearch: mocks.patchSearch,
    },
  };
});

vi.mock("@/platform/dialog", () => ({ open: vi.fn(async () => null) }));
vi.mock("@/platform/fileManager", () => ({
  revealInFileManager: vi.fn(async () => true),
  openDirectory: vi.fn(async () => true),
}));

const plan: PatchPlan = {
  kind: "idoc",
  excluded: 1,
  rows: [
    {
      path: "/p/idoc-core/src/main/java/com/yonyou/A.java",
      fileName: "A.java",
      module: "idoc-core",
      services: ["cloudrecord-file", "cloudrecord-imw", "cloudrecord-metadata", "cloudrecord-web"],
      shared: true,
      targetPath: "/p/idoc-core/target/classes/com/yonyou/A.class",
      status: "present",
      detail: "",
      applicable: true,
    },
    {
      path: "/p/notes.txt",
      fileName: "notes.txt",
      module: "-",
      services: [],
      shared: false,
      targetPath: "",
      status: "notProject",
      detail: "",
      applicable: false,
    },
  ],
};

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  useProject.setState({ project: null });
});

describe("iDOC patch dialog", () => {
  it("shows the backend plan and exports the checked files", async () => {
    mocks.patchPlan.mockResolvedValue({ status: "ok", data: plan });
    mocks.patchExport.mockResolvedValue({
      status: "ok",
      data: {
        zipPath: "/out/YGD_1.zip",
        fileCount: 6,
        missingClassCount: 0,
        packageDir: null,
        frontendFolder: null,
        patchName: "YGD_1",
      },
    });
    openPatchDialog("idoc", ["/p/idoc-core"]);
    render(<PatchDialogHost />);

    expect(await screen.findByText("All services")).toBeTruthy();
    expect(screen.getByText("notes.txt")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Export" }));
    await waitFor(() => expect(mocks.patchExport).toHaveBeenCalledTimes(1));
    const request = mocks.patchExport.mock.calls[0]![0];
    expect(request.kind).toBe("idoc");
    expect(request.paths).toEqual(["/p/idoc-core/src/main/java/com/yonyou/A.java"]);
    expect(request.format).toBe("war");
    expect(request.includeSources).toBe(true);
  });

  it("searches for a class and adds it to the export list", async () => {
    const hit = {
      ...plan.rows[0]!,
      path: "/p/cloudrecord-web/src/main/java/com/yonyou/B.java",
      fileName: "B.java",
      module: "cloudrecord-web",
      services: ["cloudrecord-web"],
      shared: false,
    };
    mocks.patchPlan
      .mockResolvedValueOnce({ status: "ok", data: { kind: "idoc", excluded: 0, rows: [plan.rows[0]!] } })
      .mockResolvedValueOnce({ status: "ok", data: { kind: "idoc", excluded: 0, rows: [hit] } });
    mocks.patchSearch.mockResolvedValue({ status: "ok", data: [hit] });
    useProject.setState({ project: { root: "/p" } as never });
    openPatchDialog("idoc", ["/p/idoc-core"]);
    render(<PatchDialogHost />);

    fireEvent.change(await screen.findByPlaceholderText("File name or text in files"), { target: { value: "B" } });
    fireEvent.click(screen.getByRole("button", { name: "Search" }));
    await waitFor(() => expect(mocks.patchSearch).toHaveBeenCalledWith("idoc", "/p", "B", "name"));
    expect(await screen.findByText("Found 1 files")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Add to export list" }));
    await waitFor(() =>
      expect(mocks.patchPlan).toHaveBeenLastCalledWith("idoc", ["/p/cloudrecord-web/src/main/java/com/yonyou/B.java"]),
    );
    expect(await screen.findByText("Added 1 files to the export list")).toBeTruthy();
    expect((screen.getByRole("button", { name: "Export" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("keeps Export disabled when nothing is checked", async () => {
    mocks.patchPlan.mockResolvedValue({
      status: "ok",
      data: { kind: "idoc", excluded: 0, rows: [{ ...plan.rows[1]! }] },
    });
    openPatchDialog("idoc", ["/p/notes.txt"]);
    render(<PatchDialogHost />);
    const button = await screen.findByRole("button", { name: "Export" });
    expect((button as HTMLButtonElement).disabled).toBe(true);
  });
});
