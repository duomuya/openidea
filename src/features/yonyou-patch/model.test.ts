import { describe, expect, it } from "vitest";
import { compactStamp, countRows, frontendFolderName, previewName, statusLabel } from "./model";

const stamp = new Date(2026, 11, 16, 9, 5, 7, 42);

const input = (version = "", jira = "", remark = "", developer = "") => ({ version, jira, remark, developer });

describe("patch names", () => {
  it("matches the backend rules", () => {
    expect(previewName("idoc", input("8.3", "NC-1", "修正", "xjm"), stamp)).toBe(
      "YGD_20261216090507042_NC-1_修正_xjm_8.3",
    );
    expect(previewName("idoc", input(), stamp)).toBe("YGD_20261216090507042");
    expect(previewName("fbip", input("82", "NC-1", "fix", "xjm"), stamp)).toBe(
      "patch_fbip82_20261216090507042_NC-1_fix_xjm",
    );
    expect(previewName("sources", input(), stamp)).toBe("source_export_20261216090507042");
    expect(frontendFolderName(input("", "", "", "xjm"), stamp)).toBe("YGD_20261216090507042_前端补丁_xjm");
  });

  it("pads every stamp segment", () => {
    expect(compactStamp(new Date(2026, 0, 2, 3, 4, 5, 6), true)).toBe("20260102030405006");
  });
});

describe("plan summary", () => {
  it("counts rows by status and names them", () => {
    const counts = countRows([
      { status: "present" },
      { status: "present" },
      { status: "copy" },
      { status: "unmapped" },
      { status: "notProject" },
    ]);
    expect(counts).toEqual({ present: 2, missing: 0, copy: 1, unmapped: 1, notProject: 1 });
    expect(statusLabel("present")).toBe("Class found");
    expect(statusLabel("notProject")).toBe("Not an iDOC project");
  });
});
