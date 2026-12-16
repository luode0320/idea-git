import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { waitFor } from "@testing-library/react";
import type { FileMove } from "@/bindings";
import { onFilesMoved } from "@/platform/fileOps";
import { provideNotificationService } from "@/workbench/contributions";
import {
  lastFileRefactoring,
  runFileRefactoring,
  setRefactorBackendForTests,
  undoFileRefactoring,
  type FileRefactorBackend,
} from "./fileRefactor";

describe("runFileRefactoring", () => {
  let backend: FileRefactorBackend;
  const notify = vi.fn();

  beforeEach(() => {
    notify.mockReset();
    provideNotificationService({ notify });
    backend = {
      move: vi.fn(async () => 7),
      undo: vi.fn(async () => ({ moves: [{ from: "/p/b/util.ts", to: "/p/a/util.ts" }], conflicts: [] })),
    };
    setRefactorBackendForTests(backend);
  });

  afterEach(() => setRefactorBackendForTests(null));

  const moves: FileMove[] = [{ from: "/p/a/util.ts", to: "/p/b/util.ts" }];

  it("awaits move listeners and notifies them of Undo", async () => {
    let finish!: () => void;
    const gate = new Promise<void>((resolve) => {
      finish = resolve;
    });
    const listener = vi.fn(async () => {
      await gate;
    });
    const stop = onFilesMoved(listener);
    try {
      const pending = runFileRefactoring(moves, "Rename");
      await waitFor(() => expect(listener).toHaveBeenCalledWith(moves));
      expect(notify).not.toHaveBeenCalled();
      finish();
      expect(await pending).toBe("done");
      await undoFileRefactoring();
      expect(listener).toHaveBeenLastCalledWith([{ from: "/p/b/util.ts", to: "/p/a/util.ts" }]);
    } finally {
      finish();
      stop();
    }
  });

  it("moves the files and offers Undo", async () => {
    expect(await runFileRefactoring(moves, "Move")).toBe("done");
    expect(backend.move).toHaveBeenCalledWith(moves, { files: [] }, "Move");
    expect(lastFileRefactoring()?.id).toBe(7);
    const done = notify.mock.calls.map((c) => c[0]).find((n) => n.actions);
    expect(done.title).toBe("Move 'util.ts' to 'b'");
    expect(await undoFileRefactoring()).toBe(true);
    expect(backend.undo).toHaveBeenCalledWith(7);
    expect(lastFileRefactoring()).toBeNull();
  });

  it("notifies when the move fails", async () => {
    vi.mocked(backend.move).mockRejectedValueOnce(new Error("denied"));
    expect(await runFileRefactoring(moves, "Rename")).toBe("failed");
    expect(notify).toHaveBeenCalledWith(expect.objectContaining({ level: "error", body: "denied" }));
  });
});
