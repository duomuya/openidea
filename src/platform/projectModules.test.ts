/**
 * NCC (FBIP) module trees mark `src/{client,public,private}` as source roots — the
 * plugin's `NCCModuleBuilder` / `createNCCComponent` behavior our scaffolds mirror.
 */
import { beforeEach, describe, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  fsEntryKind: vi.fn<(p: string) => Promise<string>>(),
  fsReadDir: vi.fn<(p: string) => Promise<{ name: string; kind: string; targetKind?: string }[]>>(),
}));

vi.mock("./ipc", async (importOriginal) => {
  const real = await importOriginal<typeof import("./ipc")>();
  return {
    ...real,
    call: <T>(p: Promise<T>) => p,
    commands: {
      fsEntryKind: (p: string) => mocks.fsEntryKind(p),
      fsReadDir: (p: string) => mocks.fsReadDir(p),
    },
  };
});

import { addNccSourceRoots, nccSourceRoots } from "./projectModules";

/** A virtual module tree: descriptor at `dir`, the trio under `dir` and one component. */
function mockTree() {
  const dirs = new Set([
    "F:/proj/erm",
    "F:/proj/erm/src/client",
    "F:/proj/erm/src/public",
    "F:/proj/erm/src/private",
    "F:/proj/erm/collect",
    "F:/proj/erm/collect/src/public",
    "F:/proj/erm/collect/src/private",
  ]);
  const files = new Set(["F:/proj/erm/component.xml"]);
  // Probes outside the tree throw, like the real `fsEntryKind` on a missing path.
  mocks.fsEntryKind.mockImplementation(async (p) => {
    if (dirs.has(p)) return "dir";
    if (files.has(p)) return "file";
    throw new Error(`no entry ${p}`);
  });
  mocks.fsReadDir.mockResolvedValue([
    { name: "collect", kind: "dir" },
    { name: "component.xml", kind: "file" },
  ]);
}

describe("nccSourceRoots", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockTree();
  });

  it("marks the module trio and the component trio of a descriptor tree", async () => {
    expect(await nccSourceRoots("F:/proj/erm")).toEqual([
      "F:/proj/erm/src/client",
      "F:/proj/erm/src/public",
      "F:/proj/erm/src/private",
      "F:/proj/erm/collect/src/public",
      "F:/proj/erm/collect/src/private",
    ]);
  });

  it("leaves folders without a module descriptor alone", async () => {
    expect(await nccSourceRoots("F:/proj/plain")).toEqual([]);
    expect(mocks.fsReadDir).not.toHaveBeenCalled();
  });
});

describe("addNccSourceRoots", () => {
  it("merges project-relative roots, keeping marks and dropping duplicates", () => {
    const ps = addNccSourceRoots({ sourceRoots: ["src"] }, "F:/proj", [
      "F:/proj/erm/src/public",
      "F:/proj/erm/src/public",
      "F:/proj/erm/src/private",
    ]);
    expect(ps.sourceRoots).toEqual(["src", "erm/src/public", "erm/src/private"]);
  });

  it("ignores roots outside the project", () => {
    const ps = addNccSourceRoots({}, "F:/proj", ["F:/other/src/client"]);
    expect(ps.sourceRoots).toEqual([]);
  });
});
