import { beforeEach, describe, expect, it } from "vitest";
import {
  DEFAULT_LIST_ID,
  createList,
  loadBookmarks,
  renameList,
  renamePathBookmarks,
  toggleBookmark,
  togglePathBookmarks,
  updateBookmarkData,
  updateBookmarks,
  useBookmarks,
  validateListName,
  type BookmarkData,
} from "../bookmarks/store";

const data = (): BookmarkData => ({
  items: [{ path: "/p/a.ts", line: 1, text: "a", created: 1, list: DEFAULT_LIST_ID }],
  paths: [],
  lists: [{ id: DEFAULT_LIST_ID, name: "p" }],
  defaultList: DEFAULT_LIST_ID,
});

describe("bookmark lists", () => {
  it("creates, renames and validates lists", () => {
    const { data: d, id } = createList(data(), " Review ");
    expect(d.lists).toEqual([
      { id: DEFAULT_LIST_ID, name: "p" },
      { id, name: "Review" },
    ]);
    expect(validateListName(d.lists, "Review")).toMatch(/already exists/);
    expect(validateListName(d.lists, "Review", id)).toBeNull();
    expect(validateListName(d.lists, " ")).toMatch(/empty/);
    expect(renameList(d, id, "Later").lists[1]!.name).toBe("Later");
  });

  it("toggles file / folder bookmarks together and follows removals", () => {
    let d = togglePathBookmarks(data(), [{ path: "/p/x.ts", dir: false }], 1);
    d = togglePathBookmarks(
      d,
      [
        { path: "/p/x.ts", dir: false },
        { path: "/p/dir", dir: true },
      ],
      2,
    );
    expect(d.paths.map((p) => p.path)).toEqual(["/p/dir", "/p/x.ts"]);
    d = togglePathBookmarks(d, [
      { path: "/p/x.ts", dir: false },
      { path: "/p/dir", dir: true },
    ]);
    expect(d.paths).toEqual([]);
    const paths = togglePathBookmarks(data(), [{ path: "/p/dir/f.ts", dir: false }]).paths;
    expect(renamePathBookmarks(paths, "/p/dir", "/p/new").map((p) => p.path)).toEqual(["/p/new/f.ts"]);
    expect(renamePathBookmarks(paths, "/p/dir", null)).toEqual([]);
  });
});

describe("bookmark list persistence", () => {
  beforeEach(() => localStorage.clear());

  it("reads bookmarks saved before lists into the default list", () => {
    localStorage.setItem(
      "gitidea.bookmarks.v1:/proj",
      JSON.stringify([{ path: "/proj/a", line: 2, text: "", created: 1 }]),
    );
    loadBookmarks("/proj");
    const s = useBookmarks.getState();
    expect(s.lists).toEqual([{ id: DEFAULT_LIST_ID, name: "proj" }]);
    expect(s.items[0]!.list).toBe(DEFAULT_LIST_ID);
  });

  it("persists lists, the default and file bookmarks; new line bookmarks join the default list", () => {
    loadBookmarks("/q");
    let id = "";
    updateBookmarkData((d) => {
      const made = createList(d, "Two");
      id = made.id;
      return togglePathBookmarks({ ...made.data, defaultList: made.id }, [{ path: "/q/f", dir: false }]);
    });
    updateBookmarks((l) => toggleBookmark(l, "/q/a", 0, "x"));
    loadBookmarks("/other");
    loadBookmarks("/q");
    const s = useBookmarks.getState();
    expect(s.lists.map((l) => l.name)).toEqual(["q", "Two"]);
    expect(s.defaultList).toBe(id);
    expect(s.paths).toMatchObject([{ path: "/q/f", list: id }]);
    expect(s.items).toMatchObject([{ path: "/q/a", list: id }]);
    // Line bookmarks stay readable by older versions (same key, plain array).
    expect(JSON.parse(localStorage.getItem("gitidea.bookmarks.v1:/q")!)).toHaveLength(1);
  });

  it("ignores corrupt list storage", () => {
    localStorage.setItem(
      "gitidea.bookmarkLists.v1:/c",
      JSON.stringify({ lists: [{ id: 3 }], defaultList: "x", paths: [1] }),
    );
    loadBookmarks("/c");
    const s = useBookmarks.getState();
    expect(s.lists).toEqual([{ id: DEFAULT_LIST_ID, name: "c" }]);
    expect(s.defaultList).toBe(DEFAULT_LIST_ID);
    expect(s.paths).toEqual([]);
  });
});
