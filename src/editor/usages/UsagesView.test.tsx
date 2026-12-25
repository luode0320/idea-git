import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";

const openCodeLocation = vi.fn(async () => undefined);
vi.mock("@/editor/api", async (orig) => {
  const actual = await orig<typeof import("@/editor/api")>();
  return { ...actual, openCodeLocation };
});
vi.mock("@/editor/lineTokens", async (orig) => {
  const actual = await orig<typeof import("@/editor/lineTokens")>();
  return { ...actual, useLineTokens: () => null, readFileText: vi.fn(async () => ""), clearLineTokens: vi.fn() };
});

const { UsagesView } = await import("./UsagesView");
const { useUsages, useUsagesOptions } = await import("./usages");

afterEach(() => {
  useUsages.setState({ tabs: [], active: null });
  useUsagesOptions.setState({ preview: false, openInNewTab: false });
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

describe("Find Usages tool window", () => {
  it("points at Find Usages when no search has run", () => {
    render(<UsagesView />);
    expect(screen.getByText(/Use Find Usages/)).toBeTruthy();
  });

  it("shows results grouped by file and opens the clicked usage", () => {
    useUsages.setState({
      tabs: [
        {
          id: 7,
          symbol: "foo",
          loading: false,
          error: null,
          rerun: null,
          groups: [
            {
              path: "/work/a.go",
              usages: [{ path: "/work/a.go", line: 1, col: 2, endCol: 5, text: "\tfoo()" }],
            },
          ],
        },
      ],
      active: 7,
    });
    render(<UsagesView />);

    expect(screen.getByText("a.go")).toBeTruthy();
    expect(screen.getByText("Found usages")).toBeTruthy();
    const row = screen.getByRole("treeitem", { name: /foo/ });
    fireEvent.doubleClick(row);
    expect(openCodeLocation).toHaveBeenCalledWith("/work/a.go", { line: 1, col: 2 }, { focus: true });
  });
});
