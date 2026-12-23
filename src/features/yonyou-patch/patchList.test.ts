import { afterEach, describe, expect, it, vi } from "vitest";

const store = vi.hoisted(() => ({ list: [] as string[] }));

vi.mock("@/platform/ipc", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/platform/ipc")>();
  return {
    ...actual,
    commands: {
      ...actual.commands,
      patchListLoad: vi.fn(async () => ({ status: "ok", data: [...store.list] })),
      patchListAdd: vi.fn(async (paths: string[]) => {
        let added = 0;
        for (const path of paths) {
          if (path && !store.list.includes(path)) {
            store.list.push(path);
            added += 1;
          }
        }
        return {
          status: "ok",
          data: { added, total: store.list.length, listFile: "/home/user/.fbip_patch_list.txt" },
        };
      }),
      patchListClear: vi.fn(async () => {
        const count = store.list.length;
        store.list = [];
        return { status: "ok", data: count };
      }),
    },
  };
});

import { commitTargets } from "./git";
import { addToPatchList, clearPatchList, loadPatchList } from "./patchList";

afterEach(() => clearPatchList());

describe("patch list", () => {
  it("adds unique paths through the backend and clears them", async () => {
    expect((await addToPatchList(["/p/a.java", "/p/b.java"])).added).toBe(2);
    expect((await addToPatchList(["/p/b.java", "/p/c.java"])).added).toBe(1);
    expect(await loadPatchList()).toEqual(["/p/a.java", "/p/b.java", "/p/c.java"]);
    expect(await clearPatchList()).toBe(3);
    expect(await loadPatchList()).toEqual([]);
  });
});

describe("git commit arguments", () => {
  it("keeps only commit targets with an id", () => {
    expect(commitTargets([{ id: "abc", repo: "/p" }, { repo: "/p" }, "x", { id: "def" }])).toEqual([
      { id: "abc", repo: "/p" },
      { id: "def", repo: null },
    ]);
    expect(commitTargets("/not/commits")).toEqual([]);
  });
});
