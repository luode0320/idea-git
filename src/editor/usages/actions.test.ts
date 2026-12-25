import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { _setActiveEditor, type EditorDocContext } from "@/editor/api";
import { executeAction } from "@/platform/actions";
import { useContextKeys } from "@/platform/context";

const { findUsages, showUsagesPopup } = vi.hoisted(() => ({
  findUsages: vi.fn(async () => undefined),
  showUsagesPopup: vi.fn(async () => undefined),
}));
vi.mock("./usages", () => ({
  findUsages,
  showUsagesPopup,
  rerunActiveUsages: vi.fn(),
  activeUsageSearch: () => null,
  excludedFor: () => new Set(),
  usageCount: () => 0,
  usageKey: () => "",
  useUsages: { getState: () => ({ tabs: [], active: null }) },
  NONE: new Set(),
}));

const { registerUsagesActions } = await import("./actions");

const ctx: EditorDocContext = { doc: 1, path: "/work/app/main.go", language: "go", uiMode: "Go", readOnly: false };
const originalContext = useContextKeys.getState();
let view: EditorView;
let dispose: () => void;

beforeEach(() => {
  findUsages.mockClear();
  showUsagesPopup.mockClear();
  useContextKeys.setState(
    { textEditorActive: true, editorFocus: true, toolWindowFocus: false, embeddedEditorFocus: false },
    true,
  );
  view = new EditorView({ state: EditorState.create({ doc: "func foo() {}\n" }) });
  _setActiveEditor({ view, ctx });
  dispose = registerUsagesActions();
});

afterEach(() => {
  dispose();
  _setActiveEditor(null);
  view.destroy();
  useContextKeys.setState(originalContext, true);
});

describe("usage actions", () => {
  it("runs Find Usages on the active editor", async () => {
    expect(await executeAction("find.usages")).toBe(true);
    expect(findUsages).toHaveBeenCalledWith(view);
  });

  it("runs Show Usages on the active editor", async () => {
    expect(await executeAction("find.showUsages")).toBe(true);
    expect(showUsagesPopup).toHaveBeenCalledWith(view);
  });
});
