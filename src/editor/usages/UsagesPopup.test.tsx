import { afterEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";

const openCodeLocation = vi.fn(async () => undefined);
const codePreviewExtensions = vi.fn(async () => []);
const show = vi.fn();
vi.mock("@/editor/api", async (orig) => {
  const actual = await orig<typeof import("@/editor/api")>();
  return { ...actual, openCodeLocation, codePreviewExtensions };
});
vi.mock("@/editor/lineTokens", async (orig) => {
  const actual = await orig<typeof import("@/editor/lineTokens")>();
  return { ...actual, useLineTokens: () => null, readFileText: vi.fn(async () => ""), clearLineTokens: vi.fn() };
});
vi.mock("@/workbench/contributions", async (orig) => {
  const actual = await orig<typeof import("@/workbench/contributions")>();
  return {
    ...actual,
    toolWindowService: () => ({ show, hide: vi.fn(), toggle: vi.fn(), isVisible: () => false }),
  };
});

const { UsagesPopup, filterUsages, setUsagesPopupPreview, useUsagesPopupPreview } = await import("./UsagesPopup");
const { dismissUsagesPopup, useUsages, useUsagesPopup } = await import("./usages");

const usage = (path: string, line: number, text: string) => ({ path, line, col: 2, endCol: 5, text });

function open(): void {
  useUsagesPopup.setState({
    open: true,
    anchor: { x: 0, y: 0 },
    symbol: "foo",
    loading: false,
    groups: [
      { path: "/work/a.go", usages: [usage("/work/a.go", 1, "\tfoo()"), usage("/work/a.go", 4, "x := foo()")] },
      { path: "/work/b.go", usages: [usage("/work/b.go", 0, "foo()")] },
    ],
  });
}

afterEach(() => {
  act(() => dismissUsagesPopup());
  useUsages.setState({ tabs: [], active: null });
  setUsagesPopupPreview(false);
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

describe("Show Usages popup", () => {
  it("lists usages by file and navigates to the clicked row", () => {
    open();
    render(<UsagesPopup />);

    expect(screen.getByTestId("usages-popup").getAttribute("data-total")).toBe("3");
    const rows = screen.getAllByTestId("usage-row");
    expect(rows.map((row) => [row.getAttribute("data-path"), row.getAttribute("data-line")])).toEqual([
      ["/work/a.go", "1"],
      ["/work/a.go", "4"],
      ["/work/b.go", "0"],
    ]);

    fireEvent.click(rows[2]!);
    expect(openCodeLocation).toHaveBeenCalledWith("/work/b.go", { line: 0, col: 2 });
    expect(useUsagesPopup.getState().open).toBe(false);
  });

  it("filters rows as the user types and clears the filter on Escape", () => {
    open();
    render(<UsagesPopup />);
    const popup = screen.getByTestId("usages-popup");

    fireEvent.keyDown(popup, { key: "b" });
    expect(screen.getAllByTestId("usage-row")).toHaveLength(1);

    fireEvent.keyDown(popup, { key: "Escape" });
    expect(screen.getAllByTestId("usage-row")).toHaveLength(3);
    expect(useUsagesPopup.getState().open).toBe(true);
  });

  it("hands the results to the Find Usages tool window", () => {
    open();
    render(<UsagesPopup />);

    fireEvent.click(screen.getByRole("button", { name: "Open in Find Tool Window" }));
    const tabs = useUsages.getState().tabs;
    expect(tabs).toHaveLength(1);
    expect(tabs[0]?.symbol).toBe("foo");
    expect(tabs[0]?.groups).toHaveLength(2);
    expect(show).toHaveBeenCalledWith("usages");
    expect(useUsagesPopup.getState().open).toBe(false);
  });

  it("toggles the code preview pane", () => {
    open();
    render(<UsagesPopup />);
    const toggle = screen.getByRole("button", { name: "Show Preview" });
    expect(toggle.getAttribute("aria-pressed")).toBe("false");
    expect(screen.queryByRole("region", { name: "Preview" })).toBeNull();

    fireEvent.click(toggle);
    expect(useUsagesPopupPreview.getState().preview).toBe(true);
    expect(screen.getByRole("region", { name: "Preview" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Show Preview" }));
    expect(useUsagesPopupPreview.getState().preview).toBe(false);
    expect(screen.queryByRole("region", { name: "Preview" })).toBeNull();
  });

  it("filters by file name or line text, ignoring case", () => {
    const items = [usage("/work/a.go", 1, "\tFoo()"), usage("/work/b.go", 0, "bar()")];
    expect(filterUsages(items, "foo").map((u) => u.path)).toEqual(["/work/a.go"]);
    expect(filterUsages(items, "B.GO").map((u) => u.path)).toEqual(["/work/b.go"]);
    expect(filterUsages(items, "")).toHaveLength(2);
  });
});
