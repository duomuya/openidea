/** The FBIP root marker decides the Project view's root icon. */
import { beforeEach, describe, expect, it, vi } from "vitest";

const mocks = vi.hoisted(() => ({
  fsEntryKind: vi.fn<(path: string) => Promise<string>>(),
  setFileDecorations: vi.fn(),
  projectRoot: undefined as string | undefined,
}));

vi.mock("@/platform/ipc", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/platform/ipc")>();
  return {
    ...real,
    isTauri: () => true,
    onIdeEvent: () => () => {},
    call: <T>(p: Promise<T>) => p,
    commands: { fsEntryKind: (path: string) => mocks.fsEntryKind(path) },
  };
});

vi.mock("@/platform/project", () => ({
  useProject: {
    getState: () => ({ project: mocks.projectRoot ? { root: mocks.projectRoot } : null }),
    subscribe: () => () => {},
  },
}));

vi.mock("@/workbench/contributions", () => ({
  setFileDecorations: mocks.setFileDecorations,
}));

vi.mock("@/platform/i18n", () => ({ tx: (s: string) => s }));

describe("fbip root decoration", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.projectRoot = "F:/proj";
  });

  it("gives the root the package icon when META-INF/module.xml exists", async () => {
    mocks.fsEntryKind.mockResolvedValue("file");
    const { refreshFbipDecoration } = await import("./decorations");
    await refreshFbipDecoration();
    expect(mocks.setFileDecorations).toHaveBeenCalledTimes(1);
    const [provider, map] = mocks.setFileDecorations.mock.calls[0]! as [string, Map<string, { icon?: string }>];
    expect(provider).toBe("fbip");
    expect(map.get("F:/proj")?.icon).toBe("package");
  });

  it("keeps the default icon when the marker is missing", async () => {
    mocks.fsEntryKind.mockResolvedValue("dir");
    const { refreshFbipDecoration } = await import("./decorations");
    await refreshFbipDecoration();
    const [, map] = mocks.setFileDecorations.mock.calls[0]! as [string, Map<string, unknown>];
    expect(map.size).toBe(0);
  });

  it("does nothing without an open project", async () => {
    mocks.projectRoot = undefined;
    const { refreshFbipDecoration } = await import("./decorations");
    await refreshFbipDecoration();
    expect(mocks.setFileDecorations).not.toHaveBeenCalled();
  });
});
