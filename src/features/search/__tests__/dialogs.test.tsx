import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, within } from "@testing-library/react";

vi.mock("../common/open", async (orig) => ({
  ...(await orig<typeof import("../common/open")>()),
  openLocation: vi.fn(async () => {}),
}));

const contributions = await import("@/workbench/contributions");
const { RecentPopupsOverlay, RECENT_FILES_SIZE_KEY } = await import("../recent/RecentPopups");
const { cycleSwitcher, showRecentPopup, hideRecentPopup, useRecentFiles, useRecentPopup } = await import(
  "../recent/store"
);
const { openLocation } = await import("../common/open");

const tick = () => act(() => new Promise((r) => setTimeout(r, 100)));

const duplicateFiles = ["one", "two", "three"].map((dir) => ({
  path: `/p/${dir}/index.ts`,
  relPath: `${dir}/index.ts`,
}));

function seedRecentFiles(paths: string[]) {
  useRecentFiles.setState({ scope: null, paths, loaded: true });
}

beforeEach(() => {
  localStorage.removeItem(RECENT_FILES_SIZE_KEY);
  seedRecentFiles([]);
  vi.mocked(openLocation).mockClear();
});

afterEach(() => {
  act(() => {
    hideRecentPopup();
  });
  vi.restoreAllMocks();
});

describe("Recent Files multi-selection", () => {
  async function showFiles() {
    seedRecentFiles(duplicateFiles.map((f) => f.path));
    render(<RecentPopupsOverlay />);
    act(() => showRecentPopup("files"));
    await tick();
    return screen.getByLabelText("Filter recent files");
  }
  const options = () => within(screen.getByRole("listbox", { name: "Recent files" })).getAllByRole("option");

  it("extends and shrinks a keyboard range, then opens its files in order", async () => {
    const input = await showFiles();
    fireEvent.keyDown(input, { key: "ArrowDown" });
    fireEvent.keyDown(input, { key: "ArrowUp", shiftKey: true });
    expect(options().filter((r) => r.getAttribute("aria-selected") === "true")).toHaveLength(2);
    fireEvent.keyDown(input, { key: "Enter" });
    await tick();
    expect(vi.mocked(openLocation).mock.calls.map((c) => c[0])).toEqual([
      "/p/one/index.ts",
      "/p/two/index.ts",
      "/p/one/index.ts",
    ]);
    expect(useRecentPopup.getState().open).toBeNull();
  });

  it("Delete edits the filter while it has text after the caret, else removes the file", async () => {
    const input = (await showFiles()) as HTMLInputElement;
    fireEvent.change(input, { target: { value: "index" } });
    const before = options().length;
    input.setSelectionRange(0, 0);
    fireEvent.keyDown(input, { key: "Delete" });
    await tick();
    expect(options()).toHaveLength(before);
    expect(useRecentFiles.getState().paths).toHaveLength(3);
    input.setSelectionRange(input.value.length, input.value.length);
    fireEvent.keyDown(input, { key: "Delete" });
    await tick();
    expect(options()).toHaveLength(before - 1);
    expect(useRecentFiles.getState().paths).toHaveLength(2);
  });

  it("starts a range at the initially selected previous file", async () => {
    vi.spyOn(contributions, "maybeEditorService").mockReturnValue({
      activePath: () => "/p/one/index.ts",
    } as import("@/workbench/contributions").EditorService);
    const input = await showFiles();
    expect(options()[1]).toHaveAttribute("aria-selected", "true");
    fireEvent.keyDown(input, { key: "ArrowDown", shiftKey: true });
    expect(options()[0]).toHaveAttribute("aria-selected", "false");
    expect(options()[1]).toHaveAttribute("aria-selected", "true");
    expect(options()[2]).toHaveAttribute("aria-selected", "true");
  });

  it("handles modifier clicks and resets on filter text changes", async () => {
    const input = await showFiles();
    const click = (i: number, modifiers: object) => {
      fireEvent.mouseDown(options()[i]!, modifiers);
      fireEvent.click(options()[i]!, modifiers);
    };
    click(2, { shiftKey: true });
    expect(options().filter((r) => r.getAttribute("aria-selected") === "true")).toHaveLength(3);
    click(1, { metaKey: true });
    expect(options().filter((r) => r.getAttribute("aria-selected") === "true")).toEqual([
      options()[0],
      options()[2],
    ]);
    expect(openLocation).not.toHaveBeenCalled();
    fireEvent.change(input, { target: { value: "index" } });
    expect(options().filter((r) => r.getAttribute("aria-selected") === "true")).toHaveLength(1);
    click(1, {});
    await tick();
    expect(openLocation).toHaveBeenCalledExactlyOnceWith("/p/two/index.ts", null, { side: false });
  });
});

describe("Recent Files database consoles", () => {
  afterEach(() => {
    act(() => contributions.setFileDecorations("database", new Map()));
  });

  it("uses the console's decorated title and data source icon", async () => {
    const path = "/data/scratches/consoles/db/pg/console.sql";
    seedRecentFiles([path]);
    act(() =>
      contributions.setFileDecorations(
        "database",
        new Map([[path, { tabTitle: "console [Orders]", tabIcon: "postgres" }]]),
      ),
    );
    render(<RecentPopupsOverlay />);
    act(() => showRecentPopup("files"));
    await tick();
    expect(screen.getByText("console [Orders]")).toBeInTheDocument();
  });
});

describe("Recent Files window chrome", () => {
  it("drags and resizes, and keeps the path only in the footer", async () => {
    const path = "/p/src/Orders.java";
    seedRecentFiles([path]);
    render(<RecentPopupsOverlay />);
    act(() => showRecentPopup("files"));
    await tick();

    const dialog = screen.getByRole("dialog", { name: "Recent Files" });
    const header = dialog.querySelector<HTMLElement>("[data-dialog-drag]")!;
    fireEvent.pointerDown(header, { button: 0, clientX: 10, clientY: 10 });
    fireEvent.pointerMove(window, { buttons: 1, clientX: 60, clientY: 40 });
    fireEvent.pointerUp(window);
    expect(dialog.style.translate).not.toBe("");

    fireEvent.pointerDown(screen.getByRole("separator", { name: "Resize" }), {
      button: 0,
      clientX: 0,
      clientY: 0,
    });
    fireEvent.pointerMove(window, { buttons: 1, clientX: 500, clientY: 300 });
    fireEvent.pointerUp(window);
    expect([dialog.style.width, dialog.style.height]).toEqual(["560px", "300px"]);

    expect(within(dialog).getByText("Orders.java")).toBeInTheDocument();
    expect(within(dialog).queryByText("src")).toBeNull();
    expect(dialog.querySelector("footer")!).toHaveTextContent(path);

    act(() => hideRecentPopup());
    act(() => showRecentPopup("files"));
    await tick();
    const reopened = screen.getByRole("dialog", { name: "Recent Files" });
    expect([reopened.style.width, reopened.style.height]).toEqual(["560px", "300px"]);
  });

  it("shows the directory only beside files that share a name", async () => {
    seedRecentFiles(["/p/src/a/index.ts", "/p/src/b/index.ts", "/p/src/Orders.java"]);
    render(<RecentPopupsOverlay />);
    act(() => showRecentPopup("files"));
    await tick();

    const rows = within(screen.getByRole("listbox", { name: "Recent files" })).getAllByRole("option");
    expect(rows.map((r) => r.textContent)).toEqual(["index.ts/p/src/a", "index.ts/p/src/b", "Orders.java"]);
  });
});

describe("Switcher", () => {
  it("opens the selection when Ctrl is released, once the popup closed, in the same task", async () => {
    const tab = (key: string, lastActive: number) => ({
      input: { kind: "agent-session", key },
      title: key,
      icon: "toolwindow-agents",
      lastActive,
    });
    const seen: Array<{ key: string; popup: boolean; focus: Element | null }> = [];
    seedRecentFiles([]);
    vi.spyOn(contributions, "maybeEditorService").mockReturnValue({
      openTabs: () => [tab("task-b", 2), tab("task-a", 1)],
      openPaths: () => [],
      activePath: () => null,
      openInput: async (input: { key: string }) => {
        seen.push({ key: input.key, popup: !!screen.queryByRole("dialog"), focus: document.activeElement });
      },
    } as unknown as import("@/workbench/contributions").EditorService);
    render(
      <>
        <button type="button">editor</button>
        <RecentPopupsOverlay />
      </>,
    );
    const editor = screen.getByRole("button", { name: "editor" });
    editor.focus();
    act(() => cycleSwitcher(1));
    await tick();
    expect(screen.getByRole("dialog", { name: "Switcher" })).toBeInTheDocument();
    act(() => void fireEvent.keyUp(window, { key: "Control" }));
    // The editor opened takes focus itself: the one left behind doesn't get it back first.
    expect(seen).toEqual([{ key: "task-a", popup: false, focus: document.body }]);
    expect(editor).not.toHaveFocus();
  });
});
