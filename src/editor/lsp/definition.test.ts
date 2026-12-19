// exemption: 单文件超过 200 行；三组用例共享同一套视图与事件构造，拆分会复制整套夹具并拆散 TEST-05 对同一命令的覆盖。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { EditorState, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { _addEditor, _removeEditor, _setActiveEditor, documentSynced, type EditorDocContext } from "@/editor/api";
import { executeAction } from "@/platform/actions";
import { useContextKeys } from "@/platform/context";
import type { Pos } from "@/bindings";
import { commands, type Location } from "@/platform/ipc";
import { usePlatform } from "@/platform/platformInfo";
import { useProject } from "@/platform/project";
import { maybeEditorService, provideEditorService, type EditorService } from "@/workbench/contributions";
import { registerLspActions } from "./actions";
import { definitionExtension, navigateFromPointer } from "./definition";
import { hintExtension } from "./hint";
import { lspDoc } from "./lsp";

const PATH = "/work/app/main.go";
// 第 2 行 "func foo() {}"：foo 从偏移 19 开始，括号后的空格在偏移 24。
const DOC = "package main\n\nfunc foo() {}\n";
const FOO = 19;
const GAP = 24;
const ctx: EditorDocContext = { doc: 1, path: PATH, language: "go", uiMode: "Go", readOnly: false };
const location = (path: string, start: Pos): Location => ({
  path,
  range: { start, end: { line: start.line, col: start.col + 3 } },
});
const hint = () => document.querySelector(".cm-lsp-hint")?.textContent ?? null;

let view: EditorView;
let openFile: ReturnType<typeof vi.fn>;
let previousService: EditorService | undefined;
const originalPlatform = usePlatform.getState();
const originalContext = useContextKeys.getState();
const originalProject = useProject.getState();

// 冲掉 whenAllSynced、命令调用与 openFile 之间的微任务链。
const flush = () => {
  let chain = Promise.resolve();
  for (let i = 0; i < 10; i++) chain = chain.then(() => {});
  return chain;
};

const press = (init: MouseEventInit = {}, target: EditorView = view) => {
  const event = new MouseEvent("mousedown", {
    bubbles: true,
    cancelable: true,
    button: 0,
    detail: 1,
    clientX: 10,
    clientY: 20,
    ...init,
  });
  target.contentDOM.dispatchEvent(event);
  return event;
};

const makeView = (extensions: Extension[]) =>
  new EditorView({
    state: EditorState.create({
      doc: DOC,
      extensions: [lspDoc.of(ctx), hintExtension(), ...extensions, definitionExtension()],
    }),
    parent: document.body,
  });

beforeEach(() => {
  vi.useFakeTimers();
  usePlatform.setState({ os: "macos" });
  useProject.setState({ project: null });
  openFile = vi.fn(async () => {});
  previousService = maybeEditorService();
  provideEditorService({ openFile } as unknown as EditorService);
  vi.spyOn(commands, "lspDefinition").mockResolvedValue({
    status: "ok",
    data: [location("/work/app/def.go", { line: 7, col: 2 })],
  });
  view = makeView([]);
  vi.spyOn(view, "posAtCoords").mockReturnValue(FOO);
  vi.spyOn(view, "posAndSideAtCoords").mockReturnValue({ pos: FOO, assoc: 1 });
});

afterEach(() => {
  view.destroy();
  vi.restoreAllMocks();
  provideEditorService(previousService);
  usePlatform.setState(originalPlatform);
  useContextKeys.setState(originalContext, true);
  useProject.setState(originalProject);
  vi.useRealTimers();
});

describe("modifier-click navigation", () => {
  it("asks for the definition of the clicked symbol and opens the first location", async () => {
    const event = press({ metaKey: true });
    await flush();
    expect(event.defaultPrevented).toBe(true);
    expect(view.posAtCoords).toHaveBeenCalledWith({ x: 10, y: 20 }, false);
    expect(commands.lspDefinition).toHaveBeenCalledWith(PATH, { line: 2, col: 5 });
    expect(openFile).toHaveBeenCalledWith("/work/app/def.go", {
      selection: { line: 7, col: 2 },
      scroll: undefined,
      focus: true,
    });
    expect(view.state.selection.main.head).toBe(FOO);
  });

  it("opens only the first of several returned locations", async () => {
    vi.mocked(commands.lspDefinition).mockResolvedValue({
      status: "ok",
      data: [location("/work/app/def.go", { line: 7, col: 2 }), location("/work/app/other.go", { line: 1, col: 0 })],
    });
    press({ metaKey: true });
    await flush();
    expect(openFile).toHaveBeenCalledTimes(1);
    expect(openFile).toHaveBeenCalledWith("/work/app/def.go", {
      selection: { line: 7, col: 2 },
      scroll: undefined,
      focus: true,
    });
  });

  it("leaves an unmodified double-click to the editor's word selection", async () => {
    press({ detail: 2 });
    await flush();
    expect(commands.lspDefinition).not.toHaveBeenCalled();
    expect(openFile).not.toHaveBeenCalled();
    expect(view.posAndSideAtCoords).toHaveBeenCalled();
    expect([view.state.selection.main.from, view.state.selection.main.to]).toEqual([FOO, FOO + 3]);
  });

  it("does not treat Ctrl as the navigation modifier on macOS", async () => {
    press({ ctrlKey: true });
    await flush();
    expect(commands.lspDefinition).not.toHaveBeenCalled();
    expect(openFile).not.toHaveBeenCalled();
  });

  it("uses Ctrl instead of Command on Windows hosts", async () => {
    usePlatform.setState({ os: "windows" });
    press({ metaKey: true });
    await flush();
    expect(commands.lspDefinition).not.toHaveBeenCalled();
    press({ ctrlKey: true });
    await flush();
    expect(commands.lspDefinition).toHaveBeenCalledWith(PATH, { line: 2, col: 5 });
    expect(openFile).toHaveBeenCalledTimes(1);
  });

  it("does not jump when the click lands on a non-symbol position", async () => {
    vi.mocked(view.posAtCoords).mockReturnValue(GAP);
    press({ metaKey: true });
    await flush();
    expect(navigateFromPointer(view, GAP)).toBe(false);
    expect(commands.lspDefinition).not.toHaveBeenCalled();
    expect(openFile).not.toHaveBeenCalled();
  });

  it("ignores other mouse buttons", async () => {
    const event = press({ metaKey: true, button: 2 });
    await flush();
    expect(event.defaultPrevented).toBe(false);
    expect(commands.lspDefinition).not.toHaveBeenCalled();
  });

  it("ignores a click whose coordinates map to no document offset", async () => {
    vi.mocked(view.posAtCoords).mockReturnValueOnce(null as never);
    press({ metaKey: true });
    await flush();
    expect(commands.lspDefinition).not.toHaveBeenCalled();
    expect(openFile).not.toHaveBeenCalled();
  });

  it("waits for the document to reach the backend before asking the server", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const synced = makeView([documentSynced.of(() => gate)]);
    const handle = { view: synced, ctx };
    _addEditor(handle);
    try {
      vi.spyOn(synced, "posAtCoords").mockReturnValue(FOO);
      press({ metaKey: true }, synced);
      await flush();
      expect(commands.lspDefinition).not.toHaveBeenCalled();
      release();
      await flush();
      expect(commands.lspDefinition).toHaveBeenCalledWith(PATH, { line: 2, col: 5 });
    } finally {
      _removeEditor(handle);
      synced.destroy();
    }
  });
});

describe("definition request feedback", () => {
  it("shows a hint when no declaration is found", async () => {
    vi.mocked(commands.lspDefinition).mockResolvedValue({ status: "ok", data: [] });
    press({ metaKey: true });
    await flush();
    expect(openFile).not.toHaveBeenCalled();
    expect(hint()).toBe("Cannot find declaration to go to");
  });

  it("shows the no-server hint when no language server is available", async () => {
    vi.mocked(commands.lspDefinition).mockResolvedValue({
      status: "error",
      error: { kind: "unavailable", message: "no language server" },
    });
    press({ metaKey: true });
    await flush();
    expect(openFile).not.toHaveBeenCalled();
    expect(hint()).toBe("No language server available");
  });

  it("stays silent when the request was cancelled", async () => {
    vi.mocked(commands.lspDefinition).mockResolvedValue({
      status: "error",
      error: { kind: "cancelled", message: "cancelled" },
    });
    press({ metaKey: true });
    await flush();
    expect(openFile).not.toHaveBeenCalled();
    expect(hint()).toBeNull();
  });

  it("shows the message of an unexpected failure", async () => {
    vi.mocked(commands.lspDefinition).mockRejectedValue(new Error("boom"));
    press({ metaKey: true });
    await flush();
    expect(openFile).not.toHaveBeenCalled();
    expect(hint()).toBe("boom");
  });
});

describe("go to declaration action", () => {
  it("asks for the definition at the caret", async () => {
    const dispose = registerLspActions();
    try {
      useContextKeys.setState(
        { textEditorActive: true, editorFocus: true, toolWindowFocus: false, embeddedEditorFocus: false },
        true,
      );
      _setActiveEditor({ view, ctx });
      view.dispatch({ selection: { anchor: FOO } });
      expect(await executeAction("navigate.declaration")).toBe(true);
      await flush();
      expect(commands.lspDefinition).toHaveBeenCalledWith(PATH, { line: 2, col: 5 });
      expect(openFile).toHaveBeenCalledWith("/work/app/def.go", {
        selection: { line: 7, col: 2 },
        scroll: undefined,
        focus: true,
      });
    } finally {
      _setActiveEditor(null);
      dispose();
    }
  });
});
