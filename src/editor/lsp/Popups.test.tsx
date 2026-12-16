import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";
import type { ListPopupItem, ListPreview, LspPopup } from "./popupStore";

const openFile = vi.fn(async () => undefined);
const show = vi.fn();
vi.mock("@/workbench/contributions", async (orig) => {
  const actual = await orig<typeof import("@/workbench/contributions")>();
  return {
    ...actual,
    editorService: () => ({ openFile }),
    maybeEditorService: () => ({ openFile }),
    toolWindowService: () => ({ show, hide: vi.fn(), toggle: vi.fn(), isVisible: () => false }),
  };
});

const { LspPopups } = await import("./Popups");
const { closePopup, openPopup, updatePopup, useLspPopup } = await import("./popupStore");

afterEach(() => {
  act(() => {
    closePopup();
  });
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

describe("list popup", () => {
  it("numbers rows 1-9 and runs a row by its number", () => {
    const run = vi.fn();
    openPopup({
      kind: "list",
      anchor: { x: 0, y: 0 },
      title: "Refactor This",
      numbered: true,
      items: [
        { id: "a", label: "Rename…", run: vi.fn() },
        { id: "b", label: "Inline…", run },
      ],
    });
    render(<LspPopups />);
    expect(screen.getAllByRole("option").map((o) => o.textContent)).toEqual(["1Rename…", "2Inline…"]);
    fireEvent.keyDown(screen.getByRole("listbox"), { key: "2" });
    expect(run).toHaveBeenCalledOnce();
    expect(useLspPopup.getState().popup).toBeNull();
  });

  it("opens a row's → menu with the right arrow and runs its items", () => {
    const disable = vi.fn();
    const fix = vi.fn();
    openPopup({
      kind: "list",
      anchor: { x: 0, y: 0 },
      title: "Intentions",
      items: [
        {
          id: "fix",
          label: "Typo: Change to…",
          run: fix,
          submenu: [
            { label: "Edit inspection profile setting", run: vi.fn() },
            { label: "Disable inspection", run: disable },
          ],
        },
      ],
    });
    render(<LspPopups />);
    expect(screen.getByRole("button", { name: "Typo: Change to… options" })).toBeTruthy();
    fireEvent.keyDown(screen.getByRole("listbox"), { key: "ArrowRight" });
    const menu = screen.getByRole("menu", { name: "Typo: Change to…" });
    expect([...menu.querySelectorAll('[role="menuitem"]')].map((b) => b.textContent)).toEqual([
      "Edit inspection profile setting",
      "Disable inspection",
    ]);
    fireEvent.click(screen.getByRole("menuitem", { name: "Disable inspection" }));
    expect(disable).toHaveBeenCalledOnce();
    expect(fix).not.toHaveBeenCalled();
    expect(useLspPopup.getState().popup).toBeNull();
  });

  it("reports the selected row and cleans up on close", () => {
    const onActive = [vi.fn(), vi.fn()];
    const onClose = vi.fn();
    openPopup({
      kind: "list",
      anchor: { x: 0, y: 0 },
      title: "Expressions",
      items: onActive.map((fn, i) => ({ id: `${i}`, label: `e${i}`, run: vi.fn(), onActive: fn })),
      onClose,
    });
    render(<LspPopups />);
    expect(onActive[0]).toHaveBeenCalledOnce();
    fireEvent.keyDown(screen.getByRole("listbox"), { key: "ArrowDown" });
    expect(onActive[1]).toHaveBeenCalledOnce();
    act(() => closePopup());
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("keeps the chosen intention when a quick-fix section arrives ahead of it", () => {
    const local = ["Extract variable", "Inline value"].map((label) => ({
      id: label,
      label,
      section: { id: "intentions" },
      run: vi.fn(),
    }));
    openPopup({ kind: "list", title: "Intentions", anchor: { x: 0, y: 0 }, items: local, busy: true });
    render(<LspPopups />);
    fireEvent.keyDown(screen.getByRole("listbox"), { key: "ArrowDown" });
    expect(screen.getByRole("option", { name: "Inline value", selected: true })).toBeVisible();

    const runFix = vi.fn();
    act(() =>
      updatePopup("list", {
        busy: false,
        items: [{ id: "fix", label: "Correct type", section: { id: "quick-fixes" }, run: runFix }, ...local],
      }),
    );
    expect(screen.getByRole("option", { name: "Inline value", selected: true })).toBeVisible();
    fireEvent.keyDown(screen.getByRole("listbox"), { key: "Enter" });
    expect(local[1]!.run).toHaveBeenCalledOnce();
    expect(runFix).not.toHaveBeenCalled();
  });

  it("focuses the rows, not the header's pin button, when it opens", () => {
    openPopup({
      kind: "list",
      anchor: { x: 0, y: 0 },
      title: "Choose Declaration of foo (2 found)",
      items: [
        { id: "a", label: "foo", run: vi.fn() },
        { id: "b", label: "foo", run: vi.fn() },
      ],
      pin: { label: "Open in Find Tool Window", run: vi.fn() },
    });
    render(<LspPopups />);
    expect(document.activeElement).toBe(screen.getByRole("listbox"));
  });

  it("pins the results elsewhere from the header button", () => {
    const pin = vi.fn();
    openPopup({
      kind: "list",
      anchor: { x: 0, y: 0 },
      title: "Choose Declaration of foo (2 found)",
      items: [{ id: "a", label: "foo", run: vi.fn() }],
      pin: { label: "Open in Find Tool Window", run: pin },
    });
    render(<LspPopups />);
    fireEvent.click(screen.getByRole("button", { name: "Open in Find Tool Window" }));
    expect(pin).toHaveBeenCalledOnce();
    expect(useLspPopup.getState().popup).toBeNull();
  });

  it("shows the selected row's preview, fetched lazily", async () => {
    vi.useFakeTimers();
    try {
      const preview = vi.fn(async () => ({
        kind: "diff" as const,
        lines: [{ kind: "added" as const, text: "let x = 1;" }],
      }));
      openPopup({
        kind: "list",
        anchor: { x: 0, y: 0 },
        title: "Intentions",
        items: [{ id: "a", label: "Introduce local variable", run: vi.fn() }],
        preview,
      });
      render(<LspPopups />);
      expect(preview).not.toHaveBeenCalled();
      await act(() => vi.advanceTimersByTimeAsync(200));
      expect(preview).toHaveBeenCalledOnce();
      expect(screen.getByLabelText("Preview").textContent).toBe("let x = 1;");
    } finally {
      vi.useRealTimers();
    }
  });

  describe("preview panel while moving between rows", () => {
    const UNAVAILABLE = "Preview isn't available for this action";
    const row = (id: string) => ({ id, label: `Action ${id}`, run: vi.fn() });
    const text = (value: string): ListPreview => ({ kind: "text", text: value });
    const tick = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
    const move = (key: "ArrowDown" | "ArrowUp") => fireEvent.keyDown(screen.getByRole("listbox"), { key });
    const panel = () => screen.queryByRole("region", { name: "Preview" });
    const width = () => screen.getByRole("dialog", { name: "Intentions" }).style.width;
    const open = (popup: Partial<Extract<LspPopup, { kind: "list" }>>) => {
      openPopup({
        kind: "list",
        anchor: { x: 0, y: 0 },
        title: "Intentions",
        items: [row("a"), row("b")],
        hasPreview: (item) => !item.id.startsWith("local"),
        ...popup,
      });
      render(<LspPopups />);
    };

    beforeEach(() => void vi.useFakeTimers());
    afterEach(() => void vi.useRealTimers());

    it("keeps the previous preview and the width until the next preview is ready", async () => {
      open({ preview: async (item) => text(`preview ${item.id}`) });
      const opened = width();
      await tick(200);
      expect(panel()).toHaveTextContent("preview a");
      expect(panel()).not.toHaveAttribute("aria-busy");

      move("ArrowDown");
      expect(panel()).toHaveTextContent("preview a");
      expect(panel()).toHaveAttribute("aria-busy", "true");
      expect(width()).toBe(opened);
      await tick(200);
      expect(panel()).toHaveTextContent("preview b");
      expect(panel()).not.toHaveAttribute("aria-busy");
      expect(width()).toBe(opened);
    });

    it("shows a loading hint over the previous preview only when the next one is slow", async () => {
      open({ preview: (item) => (item.id === "a" ? Promise.resolve(text("preview a")) : new Promise(() => {})) });
      await tick(200);
      move("ArrowDown");
      await tick(200);
      expect(screen.queryByRole("status")).toBeNull();
      await tick(500);
      expect(screen.getByRole("status", { name: "Loading preview…" })).toBeInTheDocument();
      expect(panel()).toHaveTextContent("preview a");
    });

    it("shows no empty panel while the first preview loads", async () => {
      open({ preview: () => new Promise(() => {}) });
      await tick(200);
      expect(panel()).toBeNull();
      await tick(500);
      expect(panel()).toContainElement(screen.getByRole("status", { name: "Loading preview…" }));
    });

    it("never opens the panel for rows without a preview", async () => {
      const preview = vi.fn(async () => text("preview"));
      open({ items: [row("local1"), row("local2")], preview });
      const closed = width();
      await tick(200);
      move("ArrowDown");
      expect(panel()).toBeNull();
      await tick(200);
      expect(panel()).toBeNull();
      expect(width()).toBe(closed);
      expect(preview).not.toHaveBeenCalled();
    });

    it("keeps the open panel on a row without a preview and says so", async () => {
      open({ items: [row("a"), row("local")], preview: async () => text("preview a") });
      const opened = width();
      await tick(200);
      move("ArrowDown");
      expect(panel()).toHaveTextContent(UNAVAILABLE);
      expect(panel()).not.toHaveAttribute("aria-busy");
      expect(width()).toBe(opened);
      fireEvent.keyDown(screen.getByRole("listbox"), { key: "z" });
      expect(panel()).toBeNull();
      expect(width()).toBe(opened);
    });

    it("shows a row's preview again at once, without asking for it twice", async () => {
      const preview = vi.fn(async (item: ListPopupItem) => text(`preview ${item.id}`));
      open({ preview });
      await tick(200);
      move("ArrowDown");
      await tick(200);
      move("ArrowUp");
      expect(panel()).toHaveTextContent("preview a");
      expect(panel()).not.toHaveAttribute("aria-busy");
      await tick(200);
      expect(preview).toHaveBeenCalledTimes(2);
    });

    it("ignores a late answer for a row already left", async () => {
      const answers = new Map<string, (preview: ListPreview) => void>();
      const signals = new Map<string, AbortSignal>();
      open({
        preview: (item, signal) => {
          signals.set(item.id, signal);
          return new Promise((resolve) => answers.set(item.id, resolve));
        },
      });
      await tick(200);
      move("ArrowDown");
      expect(signals.get("a")!.aborted).toBe(true);
      await tick(200);
      answers.get("b")!(text("preview b"));
      await tick(0);
      answers.get("a")!(text("preview a"));
      await tick(0);
      expect(panel()).toHaveTextContent("preview b");
      move("ArrowUp");
      expect(panel()).toHaveAttribute("aria-busy", "true");
    });

    it("asks again after a failure", async () => {
      const preview = vi.fn(async (item: ListPopupItem) => {
        if (item.id === "a" && preview.mock.calls.length === 1) throw new Error("boom");
        return text(`preview ${item.id}`);
      });
      open({ preview });
      await tick(200);
      expect(panel()).toHaveTextContent("Could not load the preview");
      move("ArrowDown");
      await tick(200);
      move("ArrowUp");
      await tick(200);
      expect(panel()).toHaveTextContent("preview a");
    });

    it("drops cached previews when the items are replaced, even under the same id", async () => {
      let version = 1;
      const preview = vi.fn(async (item: ListPopupItem) => text(`preview ${item.id}${version}`));
      open({ preview });
      await tick(200);
      expect(panel()).toHaveTextContent("preview a1");
      version = 2;
      act(() => updatePopup("list", { items: [row("a"), row("b")] }));
      expect(panel()).toHaveAttribute("aria-busy", "true");
      await tick(200);
      expect(panel()).toHaveTextContent("preview a2");
    });

    it("drops cached previews when the document they were computed from changes", async () => {
      let doc = 1;
      open({ preview: async (item) => text(`preview ${item.id}${doc}`), previewSource: () => doc });
      await tick(200);
      move("ArrowDown");
      await tick(200);
      doc = 2;
      move("ArrowUp");
      expect(panel()).toHaveAttribute("aria-busy", "true");
      await tick(200);
      expect(panel()).toHaveTextContent("preview a2");
    });
  });
});
