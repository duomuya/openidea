import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { NccPatchDialog } from "./NccPatchDialog";
import { openPatchDialog, useFbipDialog } from "./store";

const mocks = vi.hoisted(() => ({
  fbipPatchPlan: vi.fn(),
  fbipPatchExport: vi.fn(),
  openDirectory: vi.fn(async () => true),
  openWithSystemApp: vi.fn(async () => true),
}));

vi.mock("@/platform/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/platform/ipc")>();
  return {
    ...actual,
    commands: {
      ...actual.commands,
      fbipPatchPlan: mocks.fbipPatchPlan,
      fbipPatchExport: mocks.fbipPatchExport,
    },
  };
});
vi.mock("@/platform/fileManager", () => ({
  openDirectory: mocks.openDirectory,
  openWithSystemApp: mocks.openWithSystemApp,
}));
vi.mock("@/platform/dialog", () => ({ open: vi.fn(async () => null) }));

beforeEach(() => {
  // The export needs a Home and a directory; the dialog reads them from its settings.
  localStorage.setItem(
    "openidea.fbip.settings.v1",
    JSON.stringify({ homePath: "/home", exportPath: "/out", provider: "yonyou", department: "1" }),
  );
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  localStorage.clear();
  useFbipDialog.setState({ current: null });
});

describe("NCC patch dialog", () => {
  it("opens the zip with the system app and the folder holding it after an export", async () => {
    mocks.fbipPatchPlan.mockResolvedValue({
      status: "ok",
      data: [{ path: "/p/arcp/src/client/A.java", module: "arcp", displayPath: "/arcp/src/client/A.java" }],
    });
    mocks.fbipPatchExport.mockResolvedValue({
      status: "ok",
      data: { zipPath: "/out/patch_补丁_V1_yonyou_x.zip", fileCount: 3 },
    });
    openPatchDialog(["/p/arcp/src/client/A.java"]);
    render(<NccPatchDialog />);

    // The plan's editable module column shows the FBIP module of the selected file.
    expect(await screen.findByDisplayValue("arcp")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Export" }));
    await waitFor(() => expect(mocks.fbipPatchExport).toHaveBeenCalledTimes(1));
    expect(await screen.findByText(/Exported 3 files to \/out/)).toBeTruthy();

    // The patch itself goes to the system's default archive app (double-click semantics).
    fireEvent.click(await screen.findByRole("button", { name: "Open Patch" }));
    await waitFor(() => expect(mocks.openWithSystemApp).toHaveBeenCalledWith("/out/patch_补丁_V1_yonyou_x.zip"));

    // The directory holding the zip — navigated into, not revealed (which opens its parent).
    fireEvent.click(await screen.findByRole("button", { name: "Open Patch Folder" }));
    await waitFor(() => expect(mocks.openDirectory).toHaveBeenLastCalledWith("/out"));
  });
});
