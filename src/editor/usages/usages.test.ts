import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { commands, type Location } from "@/platform/ipc";
import {
  activeUsageSearch,
  closeUsageTab,
  fetchUsages,
  groupUsages,
  openUsageTab,
  pinUsageTab,
  replaceUsageTab,
  toggleExcludedUsages,
  trimPreview,
  usageCount,
  useUsages,
  type Usage,
  type UsageSearch,
} from "./usages";

const { readFileText, clearLineTokens } = vi.hoisted(() => ({
  readFileText: vi.fn<(path: string) => Promise<string>>(),
  clearLineTokens: vi.fn<() => void>(),
}));

vi.mock("@/editor/lineTokens", () => ({ readFileText, clearLineTokens }));

const loc = (path: string, line: number, col: number, endLine = line, endCol = col + 3): Location => ({
  path,
  range: { start: { line, col }, end: { line: endLine, col: endCol } },
});

beforeEach(() => {
  readFileText.mockReset();
  clearLineTokens.mockReset();
  readFileText.mockImplementation(async (path: string) => {
    if (path === "/work/a.go") return "package main\n\tfunc foo() {}\n";
    throw new Error("unreadable");
  });
});

afterEach(() => {
  useUsages.setState({ tabs: [], active: null });
  vi.restoreAllMocks();
});

describe("usage grouping", () => {
  it("groups by file, sorts by position, dedupes and attaches line previews", () => {
    const files = new Map<string, readonly string[] | null>([
      ["/work/a.go", ["package main", "\tfunc foo() {}", "x"]],
      ["/work/b.go", null],
    ]);
    const groups = groupUsages(
      [
        loc("/work/b.go", 0, 1),
        loc("/work/a.go", 1, 6, 1, 9),
        loc("/work/a.go", 1, 6, 1, 9),
        loc("/work/a.go", 2, 4, 3, 1),
      ],
      files,
    );

    expect(groups.map((g) => g.path)).toEqual(["/work/a.go", "/work/b.go"]);
    expect(groups[0]!.usages).toEqual([
      { path: "/work/a.go", line: 1, col: 6, endCol: 9, text: "\tfunc foo() {}" },
      { path: "/work/a.go", line: 2, col: 4, endCol: 4, text: "x" },
    ]);
    expect(groups[1]!.usages).toEqual([{ path: "/work/b.go", line: 0, col: 1, endCol: 4, text: "" }]);
    expect(usageCount(groups)).toBe(3);
  });

  it("trims a preview line and shifts the highlight range by the removed indent", () => {
    const usage: Usage = { path: "/a", line: 0, col: 4, endCol: 7, text: "  foo bar" };
    expect(trimPreview(usage)).toEqual({ text: "foo bar", textCol: 2, from: 2, to: 5 });
  });
});

describe("fetchUsages", () => {
  it("asks the backend for references without the declaration and reads previews from disk", async () => {
    const references = vi
      .spyOn(commands, "lspReferences")
      .mockResolvedValue({ status: "ok", data: [loc("/work/a.go", 1, 6, 1, 9)] });

    const groups = await fetchUsages({ path: "/work/a.go", line: 1, col: 6, word: "foo" });

    expect(clearLineTokens).toHaveBeenCalledTimes(1);
    expect(references).toHaveBeenCalledWith("/work/a.go", { line: 1, col: 6 }, false);
    expect(groups).toEqual([
      {
        path: "/work/a.go",
        usages: [{ path: "/work/a.go", line: 1, col: 6, endCol: 9, text: "\tfunc foo() {}" }],
      },
    ]);
  });

  it("keeps a usage whose file cannot be read with an empty preview", async () => {
    vi.spyOn(commands, "lspReferences").mockResolvedValue({ status: "ok", data: [loc("/work/b.go", 0, 1)] });

    const groups = await fetchUsages({ path: "/work/b.go", line: 0, col: 1, word: "bar" });

    expect(groups).toEqual([
      { path: "/work/b.go", usages: [{ path: "/work/b.go", line: 0, col: 1, endCol: 4, text: "" }] },
    ]);
  });
});

describe("usage tabs and exclusion", () => {
  const search = (id: number, symbol: string): UsageSearch => ({
    id,
    symbol,
    loading: false,
    groups: [],
    error: null,
    rerun: null,
  });

  it("replaces the active unpinned tab, keeps pinned tabs and selects a neighbor on close", () => {
    openUsageTab(search(1, "a"));
    openUsageTab(search(2, "b"));
    expect(useUsages.getState().tabs.map((t) => t.id)).toEqual([2]);
    pinUsageTab(2, true);
    openUsageTab(search(3, "c"));
    expect(useUsages.getState().tabs.map((t) => t.id)).toEqual([2, 3]);
    expect(activeUsageSearch(useUsages.getState())?.id).toBe(3);
    expect(replaceUsageTab(3, search(4, "c2"))).toBe(true);
    expect(useUsages.getState().tabs.map((t) => [t.id, t.pinned])).toEqual([
      [2, true],
      [4, undefined],
    ]);
    closeUsageTab(4);
    expect(useUsages.getState().tabs.map((t) => t.id)).toEqual([2]);
    expect(useUsages.getState().active).toBe(2);
  });

  it("toggles exclusion of a group between excluded and included", () => {
    const items: Usage[] = [
      { path: "/a.go", line: 1, col: 0, endCol: 3, text: "foo" },
      { path: "/a.go", line: 2, col: 0, endCol: 3, text: "foo" },
    ];
    const first = toggleExcludedUsages(new Set(), items);
    expect(first.size).toBe(2);
    expect(toggleExcludedUsages(first, items).size).toBe(0);
  });
});
