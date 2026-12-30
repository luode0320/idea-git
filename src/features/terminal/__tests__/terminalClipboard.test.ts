import { createElement } from "react";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, waitFor } from "@testing-library/react";
import { useContextMenuStore } from "@/ui";
import { useProject } from "@/platform/project";
import { TerminalView } from "../TerminalView";
import { activeSession, unbindTerminals, useTerminals } from "../store";
import { TerminalSession } from "../session";

const { readClipboardPlainText, writeClipboardText } = vi.hoisted(() => ({
  readClipboardPlainText: vi.fn(async () => ""),
  writeClipboardText: vi.fn(async () => {}),
}));

vi.mock("@/platform/clipboard", async (original) => {
  const real = await original<typeof import("@/platform/clipboard")>();
  return { ...real, readClipboardPlainText, writeClipboardText };
});

const originalGetContext = HTMLCanvasElement.prototype.getContext;

beforeAll(() => {
  HTMLCanvasElement.prototype.getContext = function (this: HTMLCanvasElement, contextId: string, ...args: never[]) {
    const original = originalGetContext as unknown as (
      this: HTMLCanvasElement,
      id: string,
      ...rest: never[]
    ) => unknown;
    const context = original.call(this, contextId, ...args);
    if (contextId !== "2d" || !context) return context;
    return new Proxy(context as object, {
      get(target, prop) {
        const value = (target as Record<PropertyKey, unknown>)[prop];
        if (value !== undefined) return typeof value === "function" ? value.bind(target) : value;
        return () => {};
      },
      set(target, prop, value) {
        (target as Record<PropertyKey, unknown>)[prop] = value;
        return true;
      },
    });
  } as typeof HTMLCanvasElement.prototype.getContext;
});

afterAll(() => {
  HTMLCanvasElement.prototype.getContext = originalGetContext;
});

function makeSession() {
  return new TerminalSession({
    key: "s1",
    cwd: "/tmp",
    onChange: vi.fn(),
    onFocus: vi.fn(),
  });
}

async function writeTerm(session: TerminalSession, text: string) {
  await new Promise<void>((resolve) => session.term.write(text, resolve));
}

async function renderTerminal() {
  useProject.setState({ project: { root: "/tmp" } as never });
  render(createElement(TerminalView));
  const host = await waitFor(() => {
    const el = document.querySelector<HTMLElement>(".gitidea-terminal-host");
    if (!el) throw new Error("terminal host not mounted");
    return el;
  });
  return host;
}

beforeEach(() => {
  writeClipboardText.mockClear();
  readClipboardPlainText.mockReset().mockResolvedValue("");
  useContextMenuStore.setState({ menu: null });
});

afterEach(() => {
  vi.useRealTimers();
  unbindTerminals();
  useTerminals.setState({ tabs: [], activeTab: null, sessions: {} });
  useProject.setState({ project: null, settings: null });
  useContextMenuStore.setState({ menu: null });
});

describe("terminal selection clipboard", () => {
  it("copies the selected text automatically after the debounce", async () => {
    const session = makeSession();
    await writeTerm(session, "hello world");
    vi.useFakeTimers();
    session.term.select(0, 0, 5);
    await vi.advanceTimersByTimeAsync(50);
    expect(writeClipboardText).toHaveBeenCalledExactlyOnceWith("hello");
    session.dispose();
  });

  it("flushes a pending selection copy immediately", async () => {
    const session = makeSession();
    await writeTerm(session, "hello world");
    session.term.select(0, 0, 5);
    await session.flushSelectionCopy();
    expect(writeClipboardText).toHaveBeenCalledExactlyOnceWith("hello");
    session.dispose();
  });

  it("pastes clipboard text into the terminal", async () => {
    const session = makeSession();
    const paste = vi.spyOn(session.term, "paste");
    session.pasteText("echo hi\r\nls");
    expect(paste).toHaveBeenCalledExactlyOnceWith("echo hi\r\nls");
    session.dispose();
  });
});

describe("terminal context menu", () => {
  it("pastes directly on right click when the clipboard has text", async () => {
    readClipboardPlainText.mockResolvedValue("echo hi");
    const host = await renderTerminal();
    const session = activeSession()!;
    const paste = vi.spyOn(session, "pasteText");

    fireEvent.contextMenu(host, { clientX: 10, clientY: 20 });

    await waitFor(() => expect(paste).toHaveBeenCalledExactlyOnceWith("echo hi"));
    expect(useContextMenuStore.getState().menu).toBeNull();
  });

  it("opens the terminal menu on right click when the clipboard has no text", async () => {
    const host = await renderTerminal();

    fireEvent.contextMenu(host, { clientX: 10, clientY: 20 });

    await waitFor(() => expect(useContextMenuStore.getState().menu).not.toBeNull());
    const items = useContextMenuStore.getState().menu!.items;
    const labels = items.flatMap((item) => ("label" in item ? [item.label] : []));
    expect(labels).toEqual(expect.arrayContaining(["Copy", "Paste"]));
    expect(items.find((item) => "label" in item && item.label === "Copy")).toMatchObject({ disabled: true });
  });

  it("opens the terminal menu on middle click even when the clipboard has text", async () => {
    readClipboardPlainText.mockResolvedValue("echo hi");
    const host = await renderTerminal();
    const session = activeSession()!;
    const paste = vi.spyOn(session, "pasteText");

    fireEvent.mouseDown(host.parentElement!, { button: 1 });
    fireEvent(
      host,
      new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 1, clientX: 30, clientY: 40 }),
    );

    await waitFor(() => expect(useContextMenuStore.getState().menu).not.toBeNull());
    expect(paste).not.toHaveBeenCalled();
  });

  it("runs Copy and Paste from the terminal menu", async () => {
    const host = await renderTerminal();
    const session = activeSession()!;
    await writeTerm(session, "hello");
    session.term.selectAll();
    const selection = session.term.getSelection();
    expect(selection).toContain("hello");
    writeClipboardText.mockClear();

    fireEvent(host, new MouseEvent("auxclick", { bubbles: true, cancelable: true, button: 1, clientX: 5, clientY: 5 }));
    await waitFor(() => expect(useContextMenuStore.getState().menu).not.toBeNull());
    const items = useContextMenuStore.getState().menu!.items;
    const copy = items.find((item) => "label" in item && item.label === "Copy");
    const paste = items.find((item) => "label" in item && item.label === "Paste");
    expect(copy).toMatchObject({ disabled: false });
    if (!copy || !("run" in copy) || !copy.run || !paste || !("run" in paste) || !paste.run) {
      throw new Error("terminal menu is missing Copy or Paste");
    }

    act(() => copy.run!());
    expect(writeClipboardText).toHaveBeenCalledWith(selection);

    readClipboardPlainText.mockResolvedValue("pasted");
    const pasteText = vi.spyOn(session, "pasteText");
    act(() => paste.run!());
    await waitFor(() => expect(pasteText).toHaveBeenCalledWith("pasted"));
  });
});
