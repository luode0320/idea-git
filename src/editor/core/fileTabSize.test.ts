import { afterEach, describe, expect, it } from "vitest";
import { act, renderHook } from "@testing-library/react";
import { useProject } from "@/platform/project";
import { useDocMeta, type DocMeta } from "./model/document";
import { useFileTabSize } from "./fileTabSize";

const initialProject = useProject.getState();
const initialDocMeta = useDocMeta.getState();

afterEach(() => {
  useProject.setState(initialProject, true);
  useDocMeta.setState(initialDocMeta, true);
});

/** 构造一个只关心缩进宽度的打开文档元数据。 */
function meta(path: string, tabSize: number): DocMeta {
  return {
    doc: 1,
    path,
    language: "plaintext",
    uiMode: null,
    encoding: "utf-8",
    hasBom: false,
    lineEnding: "lf",
    readOnly: false,
    dirty: false,
    canReloadEncoding: false,
    banner: null,
    indent: { tabSize, insertSpaces: true },
  };
}

describe("useFileTabSize", () => {
  it("returns the default width without a path", () => {
    const { result } = renderHook(({ path }) => useFileTabSize(path), {
      initialProps: { path: null as string | null },
    });
    expect(result.current).toBe(4);
  });

  it("follows the open document's tab size and falls back to the file's style when not open", () => {
    const { result, rerender } = renderHook(({ path }) => useFileTabSize(path), {
      initialProps: { path: null as string | null },
    });
    act(() => {
      useDocMeta.setState({ "/work/a.unknown": meta("/work/a.unknown", 8) });
    });
    rerender({ path: "/work/a.unknown" });
    expect(result.current).toBe(8);
    rerender({ path: "/work/b.unknown" });
    expect(result.current).toBe(4);
  });
});
